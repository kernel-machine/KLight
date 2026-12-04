//! Input manager: device threads (MIDI with hot-plug, OS2L), mapping to
//! commands, learn and feedback.

use std::collections::{BTreeMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TrySendError};
use klight_model::input_map::KEYBOARD_DEVICE;
use klight_model::input_map::{InputDeviceKind, InputMessage};
use klight_model::{
    ClientId, Command, CommandSource, OperatingMode, RuntimeSnapshot, Show, WidgetId,
};

use crate::feedback::{ButtonFeedback, ControllerProfile, FeedbackTime, FeedbackTracker};
use crate::mapping::{InputEvent, Mapper, Waiting};
use crate::midi::{self, MidiEvent};
use crate::os2l::{self, Message as Os2lMessage};
use crate::os2l_server;
use crate::{ProfileOrigin, ProfileSet};

/// How many OS2L events wait for a mapper that is behind, besides its queue.
const OS2L_BACKLOG: usize = 4096;
/// How long after a button of DJ software is learned its `off` is taken for
/// the release of that press.
const LEARNED_RELEASE: Duration = Duration::from_secs(3);

/// How long a device stays probed after its last probe: a wizard that was
/// closed without a word (browser crash) must not leave the LEDs frozen.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(60);
/// The longest SysEx a probe may send.
const MAX_PROBE_SYSEX: usize = 64;

/// Whether `bytes` may be sent to a device on behalf of the profile wizard: one
/// note-on or controller change, or one short SysEx message.
pub fn validate_probe(bytes: &[u8]) -> Result<(), String> {
    match bytes {
        [0x90..=0x9F | 0xB0..=0xBF, a, b] if *a < 0x80 && *b < 0x80 => Ok(()),
        [0xF0, data @ .., 0xF7] if bytes.len() <= MAX_PROBE_SYSEX => {
            if data.iter().all(|b| *b < 0x80) {
                Ok(())
            } else {
                Err("a SysEx message has only 7-bit data bytes".into())
            }
        }
        [0xF0, ..] => Err(format!(
            "a SysEx probe is F0 .. F7 of at most {MAX_PROBE_SYSEX} bytes"
        )),
        _ => Err("a probe is one note-on, one controller change or one SysEx message".into()),
    }
}

/// What the input subsystem needs from the engine process.
pub trait InputHost: Send + Sync + 'static {
    fn show(&self) -> Arc<Show>;
    fn runtime(&self) -> Arc<RuntimeSnapshot>;
    fn submit(&self, source: CommandSource, command: Command);
    fn now_us(&self) -> u64;
    /// Current musical beat position (for LEDs that blink on the beat).
    fn beat(&self) -> f64;
    /// What the layers below give each channel fader (soft takeover).
    fn fader_levels(&self) -> Vec<(WidgetId, f32)>;
    /// Feedback for a controller attached to a remote client.
    fn send_bridge(&self, client: ClientId, device: &str, bytes: Vec<u8>);
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct InputDeviceStatus {
    pub name: String,
    pub kind: String,
    pub connected: bool,
    /// Messages received from the device since start (clock pulses are not
    /// counted: they never stop and would keep an activity lamp lit).
    pub events: u64,
    /// What the device sent last (clock excluded): with `events`, a client
    /// can tell a new press of the same control from no change.
    pub last_message: Option<InputMessage>,
}

/// State of the Ableton Link driver.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LinkStatus {
    /// Joined to the network: Link is the chosen tempo source.
    pub enabled: bool,
    pub peers: u32,
}

/// How long a key release waits for room in a full mapper queue.
const KEY_RELEASE_WAIT: Duration = Duration::from_millis(250);

/// Hands a key to the mapper. A press may be dropped when the queue is full
/// (the key is pressed again); a release may not, or what it pressed stays
/// pressed: it waits a little for room. Neither is dropped without a word.
fn send_key(tx: &Sender<Raw>, raw: Raw) {
    let down = matches!(raw, Raw::Key { down: true, .. });
    let sent = if down {
        match tx.try_send(raw) {
            Ok(()) | Err(TrySendError::Disconnected(_)) => true,
            Err(TrySendError::Full(_)) => false,
        }
    } else {
        match tx.send_timeout(raw, KEY_RELEASE_WAIT) {
            Ok(()) | Err(crossbeam_channel::SendTimeoutError::Disconnected(_)) => true,
            Err(crossbeam_channel::SendTimeoutError::Timeout(_)) => false,
        }
    };
    if !sent {
        let what = if down { "press" } else { "release" };
        tracing::warn!("input queue full: key {what} dropped");
    }
}

/// Hands the end of a probe to the mapper. Like a key release it may not be
/// dropped (the device would get no feedback until [`PROBE_TIMEOUT`]), so it
/// waits a little for room; false, and a warning, if there was none.
fn send_probe_end(tx: &Sender<Raw>, device: &str) -> bool {
    let raw = Raw::ProbeEnd {
        device: device.to_owned(),
    };
    match tx.send_timeout(raw, KEY_RELEASE_WAIT) {
        Ok(()) | Err(crossbeam_channel::SendTimeoutError::Disconnected(_)) => true,
        Err(crossbeam_channel::SendTimeoutError::Timeout(_)) => {
            tracing::warn!(
                "input queue full: end of the LED test on {device} dropped, \
                 its feedback resumes when the test times out"
            );
            false
        }
    }
}

/// Result of MIDI learn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Learned {
    pub device: String,
    pub message: InputMessage,
}

type LearnReply = Box<dyn FnOnce(Learned) + Send>;

enum Raw {
    Midi {
        device: String,
        bytes: Vec<u8>,
        at_us: u64,
    },
    Bridge {
        client: ClientId,
        device: String,
        bytes: Vec<u8>,
    },
    /// A key of a client's keyboard.
    Key {
        client: ClientId,
        code: String,
        ctrl: bool,
        shift: bool,
        alt: bool,
        down: bool,
    },
    Connected {
        device: String,
    },
    /// A button or a command of DJ software.
    Os2l {
        device: String,
        event: InputEvent,
    },
    /// DJ software connected: it has to be told every light.
    Os2lConnected {
        device: String,
    },
    /// The last DJ software of a device went away.
    Os2lEmpty {
        device: String,
    },
    /// The OS2L thread (re)started: it has no connection, whatever it had.
    Os2lStarted,
    /// The profile wizard sets an LED by hand: these exact bytes go to the device.
    Probe {
        device: String,
        bytes: Vec<u8>,
    },
    /// The wizard is done with the device: normal feedback starts again.
    ProbeEnd {
        device: String,
    },
}

#[derive(Default)]
struct Shared {
    /// By name and kind: devices of two kinds may share a name.
    statuses: Mutex<BTreeMap<(String, String), InputDeviceStatus>>,
    /// Messages received per device (survives reconnects).
    events: Mutex<BTreeMap<String, u64>>,
    /// The last message of each device (clock pulses excluded).
    last_messages: Mutex<BTreeMap<String, InputMessage>>,
    learn: Mutex<Option<LearnReply>>,
    /// Learn in the sandbox: the control caught is held back from the live.
    hold: Mutex<crate::hold::LearnHold>,
    /// Shared so the feedback loop can use it without copying every profile.
    profiles: Mutex<Arc<BTreeMap<String, ControllerProfile>>>,
    /// Where each profile comes from (a profile without an entry is shipped).
    origins: Mutex<BTreeMap<String, ProfileOrigin>>,
    #[cfg(feature = "midi")]
    outputs: Mutex<BTreeMap<String, midir::MidiOutputConnection>>,
    bridges: Mutex<BTreeMap<String, ClientId>>,
    /// Faders and knobs whose physical control has not caught up yet.
    waiting: Mutex<Vec<Waiting>>,
    /// The port each open OS2L input listens on.
    os2l_ports: Mutex<BTreeMap<String, u16>>,
    /// How long a device stays probed without a new probe; 0 is the default.
    probe_timeout_ms: AtomicU64,
    #[cfg(feature = "link")]
    link: crate::link::LinkShared,
}

pub struct InputManager {
    stop: Arc<AtomicBool>,
    tx: Sender<Raw>,
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl InputManager {
    pub fn start<H: InputHost>(
        host: Arc<H>,
        profiles: BTreeMap<String, ControllerProfile>,
    ) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = crossbeam_channel::bounded::<Raw>(4096);
        let shared = Arc::new(Shared::default());
        if let Ok(mut p) = shared.profiles.lock() {
            *p = Arc::new(profiles);
        }
        // Feedback for DJ software, from the mapper to the OS2L thread.
        let (feedback_tx, feedback_rx) = crossbeam_channel::bounded::<(String, Vec<u8>)>(1024);
        let mut threads = Vec::new();
        {
            let (stop, shared, host) = (stop.clone(), shared.clone(), host.clone());
            threads.push(
                std::thread::Builder::new()
                    .name("klight-input".into())
                    .spawn(move || {
                        guarded("input mapper", &stop, || {
                            mapper_loop(&*host, &rx, &feedback_tx, &shared, &stop)
                        });
                    })?,
            );
        }
        #[cfg(feature = "midi")]
        {
            let (stop, shared, tx, host) = (stop.clone(), shared.clone(), tx.clone(), host.clone());
            threads.push(
                std::thread::Builder::new()
                    .name("klight-midi".into())
                    .spawn(move || {
                        guarded("midi scanner", &stop, || {
                            midi_scan_loop(&*host, &tx, &shared, &stop)
                        });
                    })?,
            );
        }
        {
            let (stop, shared, tx, host) = (stop.clone(), shared.clone(), tx.clone(), host.clone());
            threads.push(
                std::thread::Builder::new()
                    .name("klight-os2l".into())
                    .spawn(move || {
                        guarded("os2l", &stop, || {
                            os2l_loop(&*host, &tx, &feedback_rx, &shared, &stop)
                        });
                    })?,
            );
        }
        #[cfg(feature = "link")]
        {
            let (stop, shared, host) = (stop.clone(), shared.clone(), host.clone());
            threads.push(
                std::thread::Builder::new()
                    .name("klight-link".into())
                    .spawn(move || {
                        guarded("ableton link", &stop, || {
                            crate::link::link_loop(&*host, &shared.link, &stop)
                        });
                    })?,
            );
        }
        Ok(Self {
            stop,
            tx,
            shared,
            threads,
        })
    }

    /// The next message from any device is reported to `reply`.
    pub fn learn(&self, reply: LearnReply) {
        if let Ok(mut l) = self.shared.learn.lock() {
            *l = Some(reply);
        }
    }

    /// Learn for the sandbox (SPEC §8.5): like [`Self::learn`], and once a
    /// control is caught every message of it is held back from the live until
    /// [`Self::end_learn_hold`] (the learn confirmed or cancelled).
    pub fn learn_held(&self, reply: LearnReply) {
        if let Ok(mut h) = self.shared.hold.lock() {
            h.begin();
        }
        self.learn(reply);
    }

    /// The sandbox learn ended: the control is let go to the live, and a
    /// learn still waiting for a message is cancelled.
    pub fn end_learn_hold(&self) {
        if let Ok(mut h) = self.shared.hold.lock() {
            // A learn still waiting for a message is cancelled.
            if h.is_learning() {
                if let Ok(mut l) = self.shared.learn.lock() {
                    *l = None;
                }
            }
            h.end();
        }
    }

    /// Raw MIDI forwarded by a remote client acting as a bridge.
    pub fn bridge_input(&self, client: ClientId, device: &str, bytes: &[u8]) {
        let _ = self.tx.try_send(Raw::Bridge {
            client,
            device: device.to_owned(),
            bytes: bytes.to_vec(),
        });
    }

    /// A key pressed or released on the keyboard of a remote client. Held
    /// keys repeat on their own: the mapper acts on the first press only.
    pub fn key_input(&self, client: ClientId, code: &str, mods: [bool; 3], down: bool) {
        let [ctrl, shift, alt] = mods;
        send_key(
            &self.tx,
            Raw::Key {
                client,
                code: code.to_owned(),
                ctrl,
                shift,
                alt,
                down,
            },
        );
    }

    /// Controller profiles available to devices, by id (sorted by name).
    pub fn profiles(&self) -> Vec<(String, ControllerProfile)> {
        let mut v: Vec<(String, ControllerProfile)> = self
            .shared
            .profiles
            .lock()
            .map(|p| p.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        v.sort_by(|a, b| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()));
        v
    }

    /// Sends `bytes` to a device as they are, for the profile wizard, and stops
    /// its normal feedback until `probe_end` (or [`PROBE_TIMEOUT`] without
    /// another probe), so the test is not overwritten.
    pub fn probe(&self, device: &str, bytes: Vec<u8>) -> Result<(), String> {
        validate_probe(&bytes)?;
        self.tx
            .try_send(Raw::Probe {
                device: device.to_owned(),
                bytes,
            })
            .map_err(|_| "the input queue is full, try again".to_owned())
    }

    /// The wizard is done with `device`: its LEDs are brought up to date.
    pub fn probe_end(&self, device: &str) {
        send_probe_end(&self.tx, device);
    }

    /// Changes how long a probe lasts (tests, tuning).
    pub fn set_probe_timeout(&self, timeout: Duration) {
        let ms = u64::try_from(timeout.as_millis())
            .unwrap_or(u64::MAX)
            .max(1);
        self.shared.probe_timeout_ms.store(ms, Ordering::Relaxed);
    }

    /// Replaces every profile, at run time. Devices whose profile changed or
    /// went away are told again (or darkened) on the next feedback pass.
    pub fn set_profile_set(&self, set: ProfileSet) {
        if let Ok(mut o) = self.shared.origins.lock() {
            *o = set.origins;
        }
        if let Ok(mut p) = self.shared.profiles.lock() {
            *p = Arc::new(set.profiles);
        }
    }

    /// Where a profile comes from.
    pub fn profile_origin(&self, id: &str) -> ProfileOrigin {
        self.shared
            .origins
            .lock()
            .ok()
            .and_then(|o| o.get(id).copied())
            .unwrap_or(ProfileOrigin::Builtin)
    }

    /// The faders and knobs whose physical control has not caught them yet,
    /// with where the control is.
    pub fn waiting(&self) -> Vec<Waiting> {
        self.shared
            .waiting
            .lock()
            .map(|w| w.clone())
            .unwrap_or_default()
    }

    /// The port an OS2L input listens on, once it is open. An input configured
    /// with port 0 gets one chosen by the system, and this is how to find it.
    pub fn os2l_port(&self, name: &str) -> Option<u16> {
        self.shared
            .os2l_ports
            .lock()
            .ok()
            .and_then(|p| p.get(name).copied())
    }

    pub fn statuses(&self) -> Vec<InputDeviceStatus> {
        let events = self
            .shared
            .events
            .lock()
            .map(|e| e.clone())
            .unwrap_or_default();
        let last = self
            .shared
            .last_messages
            .lock()
            .map(|l| l.clone())
            .unwrap_or_default();
        self.shared
            .statuses
            .lock()
            .map(|s| {
                s.values()
                    .map(|d| InputDeviceStatus {
                        events: events.get(&d.name).copied().unwrap_or(0),
                        last_message: last.get(&d.name).cloned(),
                        ..d.clone()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The Ableton Link driver; `None` when built without it.
    pub fn link_status(&self) -> Option<LinkStatus> {
        #[cfg(feature = "link")]
        return Some(self.shared.link.status());
        #[cfg(not(feature = "link"))]
        None
    }

    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

impl Drop for InputManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Runs `f` and restarts it after a panic (last line of defence).
fn guarded(name: &str, stop: &AtomicBool, mut f: impl FnMut()) {
    while !stop.load(Ordering::Relaxed) {
        if catch_unwind(AssertUnwindSafe(&mut f)).is_ok() {
            return;
        }
        tracing::error!("{name} thread panicked; restarting");
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn set_status(shared: &Shared, name: &str, kind: &str, connected: bool) {
    if let Ok(mut s) = shared.statuses.lock() {
        s.insert(
            (name.to_owned(), kind.to_owned()),
            InputDeviceStatus {
                name: name.to_owned(),
                kind: kind.to_owned(),
                connected,
                events: 0,
                last_message: None,
            },
        );
    }
}

/// Counts one received message of a device (for the activity lamp).
fn count_event(shared: &Shared, device: &str) {
    if let Ok(mut e) = shared.events.lock() {
        let n = e.entry(device.to_owned()).or_insert(0);
        *n = n.wrapping_add(1);
    }
}

/// Remembers the last message of a device.
fn record_message(shared: &Shared, device: &str, message: &InputMessage) {
    if let Ok(mut l) = shared.last_messages.lock() {
        l.insert(device.to_owned(), message.clone());
    }
}

/// The last message a device sent, if any.
#[cfg(test)]
fn last_message(shared: &Shared, device: &str) -> Option<InputMessage> {
    shared
        .last_messages
        .lock()
        .ok()
        .and_then(|l| l.get(device).cloned())
}

/// Counts and records one received event (clock pulses are neither: they never
/// stop). Returns the message the event stands for, if it has one.
fn note_event(shared: &Shared, device: &str, ev: &InputEvent) -> Option<InputMessage> {
    // Nor is the release made up for software that went away: it sent nothing.
    if matches!(ev, InputEvent::Midi(MidiEvent::Clock) | InputEvent::Gone(_)) {
        return None;
    }
    count_event(shared, device);
    let (message, _) = ev.key_value()?;
    record_message(shared, device, &message);
    Some(message)
}

fn mapper_loop<H: InputHost + ?Sized>(
    host: &H,
    rx: &Receiver<Raw>,
    to_os2l: &Sender<(String, Vec<u8>)>,
    shared: &Shared,
    stop: &AtomicBool,
) {
    let mut mapper = Mapper::new();
    let mut feedback: BTreeMap<String, FeedbackTracker> = BTreeMap::new();
    let mut buttons: BTreeMap<String, ButtonFeedback> = BTreeMap::new();
    // The profiles of the last feedback pass, to see which ones changed.
    let mut known_profiles: Option<Arc<BTreeMap<String, ControllerProfile>>> = None;
    // Devices the profile wizard is testing, and when they were last probed.
    let mut probing: BTreeMap<String, Instant> = BTreeMap::new();
    // The button just learned by its press, whose release is still to come.
    let mut learned: Option<(String, InputMessage, Instant)> = None;
    let mut last_feedback = Instant::now();
    let start = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(raw) => {
                let show = host.show();
                let rt = host.runtime();
                let (device, events, source, at_us) = match raw {
                    Raw::Midi {
                        device,
                        bytes,
                        at_us,
                    } => {
                        let src = CommandSource::Midi {
                            device: device.clone(),
                        };
                        (
                            device,
                            midi::parse(&bytes)
                                .into_iter()
                                .map(InputEvent::Midi)
                                .collect::<Vec<_>>(),
                            src,
                            at_us,
                        )
                    }
                    Raw::Bridge {
                        client,
                        device,
                        bytes,
                    } => {
                        if let Ok(mut b) = shared.bridges.lock() {
                            b.insert(device.clone(), client);
                        }
                        let src = CommandSource::Remote { client };
                        (
                            device,
                            midi::parse(&bytes)
                                .into_iter()
                                .map(InputEvent::Midi)
                                .collect::<Vec<_>>(),
                            src,
                            host.now_us(),
                        )
                    }
                    Raw::Key {
                        client,
                        code,
                        ctrl,
                        shift,
                        alt,
                        down,
                    } => {
                        let event = InputEvent::Key {
                            code,
                            ctrl,
                            shift,
                            alt,
                            down,
                        };
                        // Any client's keyboard is one device: a key held on
                        // two of them is one key held.
                        (
                            KEYBOARD_DEVICE.to_owned(),
                            vec![event],
                            CommandSource::Remote { client },
                            host.now_us(),
                        )
                    }
                    Raw::Probe { device, bytes } => {
                        probing.insert(device.clone(), Instant::now());
                        send_feedback(host, shared, &device, bytes);
                        continue;
                    }
                    Raw::ProbeEnd { device } => {
                        if probing.remove(&device).is_some() {
                            if let Some(f) = feedback.get_mut(&device) {
                                f.resync();
                            }
                        }
                        continue;
                    }
                    Raw::Connected { device } => {
                        mapper.reset_device(&device);
                        if let Some(f) = feedback.get_mut(&device) {
                            f.resync();
                        }
                        continue;
                    }
                    Raw::Os2l { device, event } => {
                        // The software changed the light of its own button:
                        // tell it again what the light is.
                        if let Some((message @ InputMessage::Os2lButton { .. }, _)) =
                            event.key_value()
                        {
                            buttons.entry(device.clone()).or_default().touched(message);
                        }
                        let src = CommandSource::Os2l {
                            device: device.clone(),
                        };
                        (device, vec![event], src, host.now_us())
                    }
                    Raw::Os2lConnected { device } => {
                        buttons.entry(device).or_default().resync();
                        continue;
                    }
                    Raw::Os2lEmpty { device } => {
                        mapper.forget_lights(&device);
                        continue;
                    }
                    Raw::Os2lStarted => {
                        for (device, commands) in mapper.all_dj_gone(&show) {
                            for cmd in commands {
                                let source = CommandSource::Os2l {
                                    device: device.clone(),
                                };
                                host.submit(source, cmd);
                            }
                        }
                        continue;
                    }
                };
                for ev in events {
                    if let InputEvent::Midi(MidiEvent::Clock) = ev {
                        host.submit(
                            CommandSource::TimeSource {
                                name: format!("midi:{device}"),
                            },
                            Command::ClockPulse { at_us },
                        );
                        continue;
                    }
                    // Keys act in Show mode only (SPEC §10.4); a release still
                    // goes through, for a key pressed before the mode changed.
                    if matches!(ev, InputEvent::Key { down: true, .. })
                        && rt.state.mode != OperatingMode::Show
                    {
                        continue;
                    }
                    let message = note_event(shared, &device, &ev);
                    if let Some(message) = message.clone() {
                        // Keys are learned in the browser (`learnKey`): they
                        // never answer a pending MIDI learn.
                        let reply = if matches!(ev, InputEvent::Key { .. }) {
                            None
                        } else {
                            shared.learn.lock().ok().and_then(|mut l| l.take())
                        };
                        if let Some(reply) = reply {
                            // A switch sends no release.
                            if matches!(ev, InputEvent::Os2lButton { on: true, .. })
                                && !mapper.is_switch(&device, &message)
                            {
                                learned = Some((device.clone(), message.clone(), Instant::now()));
                            }
                            if let Ok(mut h) = shared.hold.lock() {
                                h.caught(&device, &message, host.now_us());
                            }
                            reply(Learned {
                                device: device.clone(),
                                message,
                            });
                            continue;
                        }
                    }
                    // The control being learned in the sandbox does not move
                    // the live while the user works on it.
                    if let Some(message) = &message {
                        let now = host.now_us();
                        let (released, held) = shared.hold.lock().map_or((None, false), |mut h| {
                            (h.poll(now), h.holds(&device, message, now))
                        });
                        if let Some((d, m)) = released {
                            mapper.let_go_control(&d, &m);
                        }
                        if held {
                            continue;
                        }
                    }
                    // The button may be told a light, and so be taken for a
                    // switch, before it is let go: that release presses nothing.
                    if is_release_of(&ev, &device, &mut learned) {
                        continue;
                    }
                    mapper.set_fader_levels(host.fader_levels());
                    for cmd in mapper.translate(&show, &rt, &device, &ev) {
                        host.submit(source.clone(), cmd);
                    }
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        }

        // Feedback every 20 ms, only differences.
        if last_feedback.elapsed() >= Duration::from_millis(20) {
            last_feedback = Instant::now();
            // A control of a sandbox learn that has been still is let go: its
            // next message catches the live value instead of moving it.
            let released = shared
                .hold
                .lock()
                .ok()
                .and_then(|mut h| h.poll(host.now_us()));
            if let Some((d, m)) = released {
                mapper.let_go_control(&d, &m);
            }
            let show = host.show();
            let rt = host.runtime();
            let blink_on = (start.elapsed().as_millis() / 250).is_multiple_of(2);
            let beat = host.beat();
            mapper.set_fader_levels(host.fader_levels());
            let waiting = mapper.waiting(&show, &rt);
            if let Ok(mut w) = shared.waiting.lock() {
                if *w != waiting {
                    *w = waiting;
                }
            }
            // A show change needs no resync: only differences are sent, and
            // controls that lost their mapping are darkened by the tracker.
            let profiles = shared
                .profiles
                .lock()
                .map(|p| Arc::clone(&p))
                .unwrap_or_default();
            // A probe nobody ended: bring the device up to date.
            let timeout = match shared.probe_timeout_ms.load(Ordering::Relaxed) {
                0 => PROBE_TIMEOUT,
                ms => Duration::from_millis(ms),
            };
            let expired: Vec<String> = probing
                .iter()
                .filter(|(_, at)| at.elapsed() >= timeout)
                .map(|(d, _)| d.clone())
                .collect();
            for device in expired {
                probing.remove(&device);
                if let Some(f) = feedback.get_mut(&device) {
                    f.resync();
                }
            }
            if let Some(old) = &known_profiles {
                if !Arc::ptr_eq(old, &profiles) {
                    for (device, change) in profile_changes(old, &profiles, &show.input_devices) {
                        match change {
                            ProfileChange::Resync => {
                                if let Some(f) = feedback.get_mut(&device) {
                                    f.resync();
                                }
                            }
                            ProfileChange::Gone(old_profile) => {
                                // No profile any more: darken what it lit.
                                if let Some(mut tracker) = feedback.remove(&device) {
                                    let none = Show::new("none");
                                    let time = FeedbackTime { blink_on, beat };
                                    let msgs = tracker.update(
                                        &none,
                                        &rt,
                                        &device,
                                        &old_profile,
                                        time,
                                        usize::MAX,
                                    );
                                    for bytes in msgs {
                                        send_feedback(host, shared, &device, bytes);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            known_profiles = Some(Arc::clone(&profiles));
            for dev in &show.input_devices {
                if matches!(dev.kind, InputDeviceKind::Os2l { .. }) {
                    // DJ software has its own protocol, and no profile. With
                    // none connected, nothing counts as told.
                    if !is_connected(shared, &dev.name) {
                        continue;
                    }
                    let tracker = buttons.entry(dev.name.clone()).or_default();
                    let time = FeedbackTime { blink_on, beat };
                    let mut lights = tracker.update(&show, &rt, &dev.name, time).into_iter();
                    while let Some(light) = lights.next() {
                        tracing::debug!(device = dev.name, ?light, "OS2L feedback");
                        let bytes = os2l::feedback(&light.name, &light.page, light.on);
                        if to_os2l.try_send((dev.name.clone(), bytes)).is_err() {
                            // Dropped: this one and the rest are said later.
                            tracker.lost(std::iter::once(light).chain(lights));
                            break;
                        }
                        mapper.light_told(&dev.name, light.message());
                    }
                    continue;
                }
                if probing.contains_key(&dev.name) {
                    continue;
                }
                let Some(profile) = dev.profile.as_ref().and_then(|p| profiles.get(p)) else {
                    continue;
                };
                let limit = usize::try_from(profile.max_messages_per_second / 50)
                    .unwrap_or(10)
                    .max(1);
                let tracker = feedback.entry(dev.name.clone()).or_default();
                let msgs = tracker.update(
                    &show,
                    &rt,
                    &dev.name,
                    profile,
                    FeedbackTime { blink_on, beat },
                    limit,
                );
                for bytes in msgs {
                    send_feedback(host, shared, &dev.name, bytes);
                }
            }
        }
    }
}

/// What a change of the profile set means for one device.
#[derive(Debug, Clone, PartialEq)]
pub enum ProfileChange {
    /// The profile is different: send everything again.
    Resync,
    /// The profile is gone; it is the one to darken the LEDs with.
    Gone(ControllerProfile),
}

/// The devices whose profile differs between `old` and `new`.
pub fn profile_changes(
    old: &BTreeMap<String, ControllerProfile>,
    new: &BTreeMap<String, ControllerProfile>,
    devices: &[klight_model::input_map::InputDeviceConfig],
) -> Vec<(String, ProfileChange)> {
    let mut out = Vec::new();
    for dev in devices {
        let Some(id) = dev.profile.as_ref() else {
            continue;
        };
        match (old.get(id), new.get(id)) {
            (Some(a), Some(b)) if a != b => out.push((dev.name.clone(), ProfileChange::Resync)),
            (Some(a), None) => out.push((dev.name.clone(), ProfileChange::Gone(a.clone()))),
            // A profile that appears: the device had none, so it is new to the tracker.
            _ => {}
        }
    }
    out
}

/// Whether `ev` releases the button just learned; its next message settles it.
fn is_release_of(
    ev: &InputEvent,
    device: &str,
    learned: &mut Option<(String, InputMessage, Instant)>,
) -> bool {
    let Some((message, value)) = ev.key_value() else {
        return false;
    };
    let same = |(d, m, _): &mut (String, InputMessage, Instant)| d == device && *m == message;
    learned
        .take_if(same)
        .is_some_and(|(.., at)| value < 0.5 && at.elapsed() < LEARNED_RELEASE)
}

fn send_feedback<H: InputHost + ?Sized>(host: &H, shared: &Shared, device: &str, bytes: Vec<u8>) {
    let bridge = shared
        .bridges
        .lock()
        .ok()
        .and_then(|b| b.get(device).copied());
    if let Some(client) = bridge {
        host.send_bridge(client, device, bytes);
        return;
    }
    #[cfg(feature = "midi")]
    if let Ok(mut outs) = shared.outputs.lock() {
        if let Some(conn) = outs.get_mut(device) {
            if let Err(e) = conn.send(&bytes) {
                tracing::warn!(device, "feedback send failed: {e}");
            }
        }
    }
}

#[cfg(feature = "midi")]
fn midi_scan_loop<H: InputHost + ?Sized>(
    host: &H,
    tx: &Sender<Raw>,
    shared: &Shared,
    stop: &AtomicBool,
) {
    use midir::{MidiInput, MidiInputConnection, MidiOutput};

    let mut inputs: BTreeMap<String, MidiInputConnection<()>> = BTreeMap::new();
    while !stop.load(Ordering::Relaxed) {
        // Inputs: connect every port (learn works with any controller);
        // devices are recognised by name after hot-plug.
        if let Ok(probe) = MidiInput::new("klight-probe") {
            let ports = probe.ports();
            let names: Vec<(String, usize)> = ports
                .iter()
                .enumerate()
                .filter_map(|(i, p)| probe.port_name(p).ok().map(|n| (n, i)))
                .collect();
            // Disconnected devices.
            let gone: Vec<String> = inputs
                .keys()
                .filter(|k| !names.iter().any(|(n, _)| n == *k))
                .cloned()
                .collect();
            for g in gone {
                inputs.remove(&g);
                if let Ok(mut o) = shared.outputs.lock() {
                    o.remove(&g);
                }
                set_status(shared, &g, "midi", false);
                tracing::warn!(device = g, "MIDI device disconnected");
            }
            for (name, idx) in names {
                if inputs.contains_key(&name) || name.contains("klight") {
                    continue;
                }
                let Ok(input) = MidiInput::new("klight") else {
                    continue;
                };
                let Some(port) = input.ports().get(idx).cloned() else {
                    continue;
                };
                let tx2 = tx.clone();
                let dev = name.clone();
                let clock_origin = host.now_us();
                let origin = Instant::now();
                match input.connect(
                    &port,
                    "klight-in",
                    move |_stamp, bytes, _| {
                        let at_us =
                            clock_origin + u64::try_from(origin.elapsed().as_micros()).unwrap_or(0);
                        let _ = tx2.try_send(Raw::Midi {
                            device: dev.clone(),
                            bytes: bytes.to_vec(),
                            at_us,
                        });
                    },
                    (),
                ) {
                    Ok(conn) => {
                        tracing::info!(device = name, "MIDI device connected");
                        inputs.insert(name.clone(), conn);
                        set_status(shared, &name, "midi", true);
                        let _ = tx.try_send(Raw::Connected {
                            device: name.clone(),
                        });
                        // Matching output for feedback.
                        if let Ok(out) = MidiOutput::new("klight") {
                            let port = out
                                .ports()
                                .into_iter()
                                .find(|p| out.port_name(p).ok().as_deref() == Some(name.as_str()));
                            if let Some(p) = port {
                                if let Ok(c) = out.connect(&p, "klight-out") {
                                    if let Ok(mut o) = shared.outputs.lock() {
                                        o.insert(name.clone(), c);
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => tracing::warn!(device = name, "cannot open MIDI input: {e}"),
                }
            }
        }
        let until = Instant::now() + Duration::from_secs(1);
        while Instant::now() < until && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Serves the configured OS2L inputs: beats go straight to the engine, with the
/// time they were read at, buttons and commands to the mapper.
fn os2l_loop<H: InputHost + ?Sized>(
    host: &H,
    tx: &Sender<Raw>,
    feedback: &Receiver<(String, Vec<u8>)>,
    shared: &Shared,
    stop: &AtomicBool,
) {
    let mut server = os2l_server::Server::advertised();
    let mut events = Vec::new();
    let mut queue = Backlog::new(tx);
    // After a panic the connections of the previous run are gone, and nothing
    // said so: no input is connected, and nothing stays held.
    disconnect_all(shared, "os2l");
    set_os2l_ports(shared, BTreeMap::new());
    queue.push(Raw::Os2lStarted);
    let mut last_check: Option<Instant> = None;
    while !stop.load(Ordering::Relaxed) {
        if last_check.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
            last_check = Some(Instant::now());
            let show = host.show();
            let wanted: BTreeMap<String, u16> = show
                .input_devices
                .iter()
                .filter_map(|d| match d.kind {
                    InputDeviceKind::Os2l { port } => Some((d.name.clone(), port)),
                    InputDeviceKind::Midi => None,
                })
                .collect();
            let failed = server.sync(&wanted, &mut events);
            for (name, e) in &failed {
                tracing::warn!(device = name, "cannot listen for OS2L: {e}");
            }
            set_os2l_ports(
                shared,
                wanted
                    .keys()
                    .filter_map(|name| Some((name.clone(), server.port_of(name)?)))
                    .collect(),
            );
            // What closing did, before the removed inputs are dropped.
            for event in events.drain(..) {
                os2l_event(host, &mut queue, shared, event);
            }
            forget_removed(shared, "os2l", &wanted);
            // Every wanted input is listed, connected once a client is.
            for name in wanted.keys() {
                list_status(shared, name, "os2l");
            }
        }
        while let Ok((device, bytes)) = feedback.try_recv() {
            server.send(&device, &bytes);
        }
        queue.flush();
        server.poll(&mut events);
        let idle = events.is_empty();
        for event in events.drain(..) {
            os2l_event(host, &mut queue, shared, event);
        }
        if idle {
            std::thread::sleep(server.idle_wait());
        }
    }
}

/// The events of OS2L on their way to the mapper, in order. The thread that
/// reads them carries the beats too, so it never waits for room in the queue:
/// what finds it full stays here (one that is lost could leave a flash lit).
struct Backlog<'a> {
    tx: &'a Sender<Raw>,
    waiting: VecDeque<Raw>,
}

impl<'a> Backlog<'a> {
    fn new(tx: &'a Sender<Raw>) -> Self {
        Self {
            tx,
            waiting: VecDeque::new(),
        }
    }

    fn push(&mut self, raw: Raw) {
        if self.waiting.len() >= OS2L_BACKLOG {
            tracing::warn!("input queue full: OS2L event dropped");
        } else {
            self.waiting.push_back(raw);
        }
        self.flush();
    }

    /// Hands over what there is room for.
    fn flush(&mut self) {
        while let Some(raw) = self.waiting.pop_front() {
            match self.tx.try_send(raw) {
                Ok(()) => {}
                Err(TrySendError::Full(raw)) => {
                    self.waiting.push_front(raw);
                    break;
                }
                // The mapper is gone: the engine is stopping.
                Err(TrySendError::Disconnected(_)) => self.waiting.clear(),
            }
        }
    }
}

fn os2l_event<H: InputHost + ?Sized>(
    host: &H,
    queue: &mut Backlog,
    shared: &Shared,
    event: os2l_server::Event,
) {
    match event {
        os2l_server::Event::Connected { device } => {
            set_status(shared, &device, "os2l", true);
            queue.push(Raw::Os2lConnected { device });
        }
        os2l_server::Event::Empty { device } => {
            set_status(shared, &device, "os2l", false);
            queue.push(Raw::Os2lEmpty { device });
        }
        os2l_server::Event::Received {
            device,
            message: Os2lMessage::Beat { bpm, pos, change },
        } => host.submit(
            CommandSource::TimeSource {
                name: format!("os2l:{device}"),
            },
            Command::Os2lBeat {
                bpm,
                pos,
                change,
                at_us: host.now_us(),
            },
        ),
        os2l_server::Event::Received { device, message } => {
            // What the software sends differs with the way its action is
            // written: the log shows it.
            tracing::debug!(device, ?message, "OS2L received");
            if let Some(event) = message.into_event() {
                queue.push(Raw::Os2l { device, event });
            }
        }
        os2l_server::Event::Released { device, control } => queue.push(Raw::Os2l {
            device,
            event: InputEvent::Gone(control),
        }),
    }
}

/// Whether DJ software is connected to an OS2L input.
fn is_connected(shared: &Shared, name: &str) -> bool {
    let key = (name.to_owned(), "os2l".to_owned());
    shared
        .statuses
        .lock()
        .is_ok_and(|s| s.get(&key).is_some_and(|d| d.connected))
}

/// Marks the devices of a kind as not connected.
fn disconnect_all(shared: &Shared, kind: &str) {
    if let Ok(mut s) = shared.statuses.lock() {
        s.values_mut()
            .filter(|d| d.kind == kind)
            .for_each(|d| d.connected = false);
    }
}

fn set_os2l_ports(shared: &Shared, ports: BTreeMap<String, u16>) {
    if let Ok(mut p) = shared.os2l_ports.lock() {
        *p = ports;
    }
}

/// Lists a device, as not connected until something says otherwise.
fn list_status(shared: &Shared, name: &str, kind: &str) {
    let key = (name.to_owned(), kind.to_owned());
    let listed = shared.statuses.lock().is_ok_and(|s| s.contains_key(&key));
    if !listed {
        set_status(shared, name, kind, false);
    }
}

/// Drops the status of the devices of a kind that are not configured any more.
fn forget_removed(shared: &Shared, kind: &str, wanted: &BTreeMap<String, u16>) {
    if let Ok(mut s) = shared.statuses.lock() {
        s.retain(|(name, _), d| d.kind != kind || wanted.contains_key(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A full queue that drains a moment later must not lose the end of a
    /// probe, or the device keeps no feedback until the probe times out.
    #[test]
    fn the_end_of_a_probe_waits_for_room_in_a_full_queue() {
        let (tx, rx) = crossbeam_channel::bounded::<Raw>(1);
        tx.try_send(Raw::ProbeEnd { device: "x".into() }).unwrap();
        let drain = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            let first = rx.recv().unwrap();
            let second = rx.recv_timeout(Duration::from_secs(1)).unwrap();
            (first, second)
        });
        assert!(send_probe_end(&tx, "pad"));
        let (_, second) = drain.join().unwrap();
        assert!(matches!(second, Raw::ProbeEnd { device } if device == "pad"));
    }

    struct NoHost;

    impl InputHost for NoHost {
        fn show(&self) -> Arc<Show> {
            Arc::new(Show::new("t"))
        }
        fn runtime(&self) -> Arc<RuntimeSnapshot> {
            Arc::default()
        }
        fn submit(&self, _: CommandSource, _: Command) {}
        fn now_us(&self) -> u64 {
            0
        }
        fn beat(&self) -> f64 {
            0.0
        }
        fn fader_levels(&self) -> Vec<(WidgetId, f32)> {
            Vec::new()
        }
        fn send_bridge(&self, _: ClientId, _: &str, _: Vec<u8>) {}
    }

    fn key(down: bool) -> Raw {
        Raw::Key {
            client: ClientId(1),
            code: "KeyG".into(),
            ctrl: false,
            shift: false,
            alt: false,
            down,
        }
    }

    /// A key release lost in a full queue would leave a Flash button pressed:
    /// it waits for the mapper to make room.
    #[test]
    fn a_key_release_waits_for_room_in_a_full_queue() {
        let (tx, rx) = crossbeam_channel::bounded::<Raw>(1);
        tx.try_send(key(true)).unwrap();
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            let first = rx.recv().unwrap();
            let second = rx.recv_timeout(Duration::from_secs(1)).ok();
            (first, second)
        });
        send_key(&tx, key(false));
        let (first, second) = reader.join().unwrap();
        assert!(matches!(first, Raw::Key { down: true, .. }));
        assert!(
            matches!(second, Some(Raw::Key { down: false, .. })),
            "the release was dropped"
        );
    }

    /// The thread that reads OS2L carries the beats, timed as they are
    /// handled: a mapper that is behind must not hold it up.
    #[test]
    fn a_full_mapper_queue_does_not_hold_up_the_beats() {
        let shared = Shared::default();
        let (tx, rx) = crossbeam_channel::bounded::<Raw>(1);
        let mut queue = Backlog::new(&tx);
        let started = Instant::now();
        for id in 1..=3 {
            let event = os2l_server::Event::Received {
                device: "dj".into(),
                message: Os2lMessage::Command { id, param: 50.0 },
            };
            os2l_event(&NoHost, &mut queue, &shared, event);
        }
        assert!(started.elapsed() < Duration::from_millis(100));
        // Nothing is lost: all arrive, in order, as the mapper makes room.
        let mut got = Vec::new();
        while let Ok(raw) = rx.try_recv() {
            if let Raw::Os2l {
                event: InputEvent::Os2lCmd { id, .. },
                ..
            } = raw
            {
                got.push(id);
            }
            queue.flush();
        }
        assert_eq!(got, vec![1, 2, 3]);
    }

    /// A MIDI port and an OS2L input may be given the same name: each has
    /// a status of its own.
    #[test]
    fn devices_of_two_kinds_may_share_a_name() {
        let shared = Shared::default();
        set_status(&shared, "dj", "os2l", true);
        set_status(&shared, "dj", "midi", true);
        assert!(is_connected(&shared, "dj"));
        list_status(&shared, "dj", "os2l");
        let listed: Vec<(String, bool)> = shared
            .statuses
            .lock()
            .map(|s| s.values().map(|d| (d.kind.clone(), d.connected)).collect())
            .unwrap_or_default();
        assert_eq!(listed, vec![("midi".into(), true), ("os2l".into(), true)]);
    }

    #[test]
    fn events_are_counted_per_device() {
        let shared = Shared::default();
        count_event(&shared, "A");
        count_event(&shared, "A");
        count_event(&shared, "B");
        let e = shared.events.lock().map(|e| e.clone()).unwrap_or_default();
        assert_eq!(e.get("A"), Some(&2));
        assert_eq!(e.get("B"), Some(&1));
    }

    fn note_on(channel: u8, note: u8) -> InputEvent {
        InputEvent::Midi(MidiEvent::NoteOn {
            channel,
            note,
            velocity: 100,
        })
    }

    #[test]
    fn the_last_message_is_recorded_per_device() {
        let shared = Shared::default();
        note_event(&shared, "A", &note_on(0, 36));
        note_event(&shared, "A", &note_on(0, 37));
        note_event(&shared, "B", &note_on(1, 40));
        assert_eq!(
            last_message(&shared, "A"),
            Some(InputMessage::MidiNote {
                channel: 0,
                note: 37
            })
        );
        assert_eq!(
            last_message(&shared, "B"),
            Some(InputMessage::MidiNote {
                channel: 1,
                note: 40
            })
        );
        assert_eq!(last_message(&shared, "C"), None);
    }

    #[test]
    fn clock_pulses_change_neither_the_count_nor_the_last_message() {
        let shared = Shared::default();
        note_event(&shared, "A", &note_on(0, 36));
        note_event(&shared, "A", &InputEvent::Midi(MidiEvent::Clock));
        let events = shared.events.lock().map(|e| e.clone()).unwrap_or_default();
        assert_eq!(events.get("A"), Some(&1));
        assert_eq!(
            last_message(&shared, "A"),
            Some(InputMessage::MidiNote {
                channel: 0,
                note: 36
            })
        );
    }
}
