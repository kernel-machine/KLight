//! OS2L: DJ software driving the console (SPEC §10.3). Its buttons and
//! commands as mappings, the feedback it gets back, and the whole path from a
//! TCP client to the engine's commands.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use klight_input::{
    ButtonFeedback, ButtonLight, FeedbackTime, InputEvent, InputHost, InputManager, Mapper,
};
use klight_model::input_map::{
    InputDeviceConfig, InputDeviceKind, InputMapping, InputMessage, InputTarget,
};
use klight_model::vc::{ButtonAction, SliderMode, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const FLASH: WidgetId = WidgetId(1);
const FADER: WidgetId = WidgetId(2);
const TOGGLE: WidgetId = WidgetId(3);
const DEVICE: &str = "dj";

fn widget(id: WidgetId, kind: WidgetKind) -> Widget {
    Widget {
        id,
        kind,
        props: WidgetProps::default(),
        function: Some(FunctionId(id.0)),
        children: Vec::new(),
    }
}

fn button(name: &str) -> InputMessage {
    InputMessage::Os2lButton {
        name: name.into(),
        page: String::new(),
    }
}

fn cmd(id: u32) -> InputMessage {
    InputMessage::Os2lCmd { id }
}

fn press(name: &str, on: bool) -> InputEvent {
    InputEvent::Os2lButton {
        name: name.into(),
        page: String::new(),
        on,
    }
}

fn command(id: u32, value: f32) -> InputEvent {
    InputEvent::Os2lCmd { id, value }
}

fn show(mappings: &[(InputMessage, InputTarget)]) -> Show {
    let mut show = Show::new("t");
    show.virtual_console.widgets = vec![
        widget(
            FLASH,
            WidgetKind::Button {
                action: ButtonAction::Flash,
            },
        ),
        widget(
            FADER,
            WidgetKind::Slider {
                mode: SliderMode::Playback,
            },
        ),
        widget(
            TOGGLE,
            WidgetKind::Button {
                action: ButtonAction::Toggle,
            },
        ),
    ];
    show.input_mappings = mappings
        .iter()
        .enumerate()
        .map(|(i, (message, target))| InputMapping {
            id: MappingId(i as u32 + 1),
            device: DEVICE.into(),
            message: message.clone(),
            target: target.clone(),
        })
        .collect();
    show
}

fn to(id: WidgetId) -> InputTarget {
    InputTarget::Widget { id }
}

fn translate(mapper: &mut Mapper, show: &Show, event: InputEvent) -> Vec<Command> {
    mapper.translate(show, &RuntimeSnapshot::default(), DEVICE, &event)
}

#[test]
fn a_button_presses_and_releases_its_widget() {
    let show = show(&[(button("strobe"), to(FLASH))]);
    let mut m = Mapper::new();
    assert_eq!(
        translate(&mut m, &show, press("strobe", true)),
        vec![Command::WidgetPress { id: FLASH }]
    );
    // Said twice, pressed once.
    assert_eq!(translate(&mut m, &show, press("strobe", true)), vec![]);
    assert_eq!(
        translate(&mut m, &show, press("strobe", false)),
        vec![Command::WidgetRelease { id: FLASH }]
    );
    // Another name, or the same on a page, is another control.
    assert_eq!(translate(&mut m, &show, press("Strobe", true)), vec![]);
    let paged = InputEvent::Os2lButton {
        name: "strobe".into(),
        page: "fx".into(),
        on: true,
    };
    assert_eq!(translate(&mut m, &show, paged), vec![]);
}

#[test]
fn a_command_sets_a_fader_at_once_without_catching_it() {
    // The widget's value is 0: a controller would have to go there first.
    let show = show(&[(cmd(1), to(FADER))]);
    let mut m = Mapper::new();
    for value in [0.5, 1.0, 0.2] {
        assert_eq!(
            translate(&mut m, &show, command(1, value)),
            vec![Command::WidgetSetValue { id: FADER, value }]
        );
    }
    assert!(m.waiting(&show, &RuntimeSnapshot::default()).is_empty());
    assert_eq!(translate(&mut m, &show, command(2, 1.0)), vec![]);
    assert_eq!(translate(&mut m, &show, command(1, f32::NAN)), vec![]);
}

#[test]
fn a_command_sets_the_grand_master_but_a_button_does_not() {
    let show = show(&[
        (cmd(1), InputTarget::GrandMaster),
        (button("gm"), InputTarget::GrandMaster),
    ]);
    let mut m = Mapper::new();
    assert_eq!(
        translate(&mut m, &show, command(1, 0.25)),
        vec![Command::SetGrandMaster { level: 0.25 }]
    );
    // Releasing a button must never take the master to zero.
    for on in [true, false, true, false] {
        assert_eq!(translate(&mut m, &show, press("gm", on)), vec![]);
    }
}

#[test]
fn a_command_on_a_flash_presses_from_half_and_releases_below() {
    let show = show(&[(cmd(7), to(FLASH))]);
    let mut m = Mapper::new();
    assert_eq!(translate(&mut m, &show, command(7, 0.4)), vec![]);
    assert_eq!(
        translate(&mut m, &show, command(7, 0.5)),
        vec![Command::WidgetPress { id: FLASH }]
    );
    // Rising further is the same press.
    assert_eq!(translate(&mut m, &show, command(7, 1.0)), vec![]);
    assert_eq!(
        translate(&mut m, &show, command(7, 0.0)),
        vec![Command::WidgetRelease { id: FLASH }]
    );
}

#[test]
fn global_actions_take_buttons_and_commands() {
    let show = show(&[
        (button("tap"), InputTarget::TapTempo),
        (cmd(3), InputTarget::Blackout),
    ]);
    let mut m = Mapper::new();
    assert_eq!(
        translate(&mut m, &show, press("tap", true)),
        vec![Command::TapTempo]
    );
    // A switch of the software says `off` at the next press.
    assert_eq!(
        translate(&mut m, &show, press("tap", false)),
        vec![Command::TapTempo]
    );
    assert_eq!(
        translate(&mut m, &show, command(3, 1.0)),
        vec![Command::ToggleBlackout]
    );
}

fn light(name: &str, on: bool) -> ButtonLight {
    ButtonLight {
        name: name.into(),
        page: String::new(),
        on,
    }
}

fn running(function: u32) -> RuntimeSnapshot {
    let mut rt = RuntimeSnapshot::default();
    rt.state.active = vec![ActiveFunction {
        id: FunctionId(function),
        level: 1.0,
        position: None,
        paused: false,
        speed: 1.0,
        playing: Vec::new(),
    }];
    rt
}

#[test]
fn buttons_are_told_their_light_when_it_changes() {
    let mut show = show(&[
        (button("strobe"), to(TOGGLE)),
        // A command has no light to tell.
        (cmd(1), to(FADER)),
    ]);
    let off = RuntimeSnapshot::default();
    let at = FeedbackTime::default();
    let mut f = ButtonFeedback::default();
    assert_eq!(
        f.update(&show, &off, DEVICE, at),
        vec![light("strobe", false)]
    );
    assert_eq!(f.update(&show, &off, DEVICE, at), vec![]);
    let on = running(TOGGLE.0);
    assert_eq!(
        f.update(&show, &on, DEVICE, at),
        vec![light("strobe", true)]
    );
    // A client that connects is told again.
    f.resync();
    assert_eq!(
        f.update(&show, &on, DEVICE, at),
        vec![light("strobe", true)]
    );
    // Another device has its own mappings.
    assert_eq!(
        ButtonFeedback::default().update(&show, &on, "other", at),
        vec![]
    );
    // The mapping goes: so does the light, once.
    show.input_mappings.clear();
    assert_eq!(
        f.update(&show, &on, DEVICE, at),
        vec![light("strobe", false)]
    );
    assert_eq!(f.update(&show, &on, DEVICE, at), vec![]);
}

#[test]
fn a_button_just_used_is_told_again() {
    let show = show(&[(button("strobe"), to(TOGGLE))]);
    let on = running(TOGGLE.0);
    let at = FeedbackTime::default();
    let mut f = ButtonFeedback::default();
    assert_eq!(f.update(&show, &on, DEVICE, at).len(), 1);
    // The software darkened its pad on release, while the light did not change.
    f.touched(button("strobe"));
    let sent: Vec<ButtonLight> = (0..6)
        .flat_map(|_| f.update(&show, &on, DEVICE, at))
        .collect();
    assert_eq!(sent, vec![light("strobe", true)]);
}

// ------------------------------------------------------------ end to end

struct Host {
    show: Mutex<Show>,
    runtime: Mutex<RuntimeSnapshot>,
    now: AtomicU64,
    sent: Mutex<Vec<(CommandSource, Command)>>,
}

impl InputHost for Host {
    fn show(&self) -> Arc<Show> {
        Arc::new(self.show.lock().unwrap().clone())
    }
    fn runtime(&self) -> Arc<RuntimeSnapshot> {
        Arc::new(self.runtime.lock().unwrap().clone())
    }
    fn submit(&self, source: CommandSource, command: Command) {
        self.sent.lock().unwrap().push((source, command));
    }
    fn now_us(&self) -> u64 {
        self.now.fetch_add(1, Ordering::SeqCst)
    }
    fn beat(&self) -> f64 {
        0.0
    }
    fn fader_levels(&self) -> Vec<(WidgetId, f32)> {
        Vec::new()
    }
    fn send_bridge(&self, _: ClientId, _: &str, _: Vec<u8>) {}
}

fn wait_for<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < until, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Reads from the client until it has received `text`.
fn expect(client: &mut TcpStream, got: &mut String, text: &str) {
    wait_for(text, || {
        let mut buf = [0u8; 1024];
        if let Ok(n) = client.read(&mut buf) {
            got.push_str(std::str::from_utf8(&buf[..n]).unwrap());
        }
        let at = got.find(text)?;
        got.drain(..at + text.len());
        Some(())
    });
}

#[test]
fn a_dj_software_connects_drives_the_console_and_leaves() {
    // A port that is free now.
    let port = TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut s = show(&[
        (button("strobe"), to(FLASH)),
        (button("wash"), to(TOGGLE)),
        (cmd(1), to(FADER)),
    ]);
    s.input_devices = vec![InputDeviceConfig {
        name: DEVICE.into(),
        kind: InputDeviceKind::Os2l { port },
        profile: None,
        feedback_active: None,
        feedback_inactive: None,
    }];
    let host = Arc::new(Host {
        show: Mutex::new(s),
        runtime: Mutex::new(RuntimeSnapshot::default()),
        now: AtomicU64::new(1_000),
        sent: Mutex::new(Vec::new()),
    });
    let manager = InputManager::start(host.clone(), Default::default()).unwrap();
    let status = || manager.statuses().into_iter().find(|d| d.name == DEVICE);
    wait_for("the server", || status().filter(|d| !d.connected));

    let mut client = wait_for("a connection", || {
        TcpStream::connect(("127.0.0.1", port)).ok()
    });
    client
        .set_read_timeout(Some(Duration::from_millis(20)))
        .unwrap();
    wait_for("connected", || status().filter(|d| d.connected));
    let mut got = String::new();
    expect(
        &mut client,
        &mut got,
        r#"{"evt":"feedback","name":"wash","state":"off"}"#,
    );

    client
        .write_all(br#"{"evt":"beat","change":true,"pos":5,"bpm":124.5,"strength":3.5}{"evt":"cmd","id":1,"param":50.0}{"evt":"btn","name":"strobe","state":"on"}"#)
        .unwrap();
    let dj = CommandSource::Os2l {
        device: DEVICE.into(),
    };
    let sent = wait_for("the commands", || {
        let sent = host.sent.lock().unwrap();
        (sent.len() >= 3).then(|| sent.clone())
    });
    assert!(
        sent.iter().any(|(source, c)| matches!(
            (source, c),
            (
                CommandSource::TimeSource { name },
                Command::Os2lBeat { bpm, pos: 5, change: true, .. }
            ) if name == "os2l:dj" && *bpm == 124.5
        )),
        "{sent:?}"
    );
    assert!(sent.contains(&(
        dj.clone(),
        Command::WidgetSetValue {
            id: FADER,
            value: 0.5
        }
    )));
    assert!(sent.contains(&(dj.clone(), Command::WidgetPress { id: FLASH })));

    // The engine says the function runs: the pad lights up.
    *host.runtime.lock().unwrap() = running(TOGGLE.0);
    expect(
        &mut client,
        &mut got,
        r#"{"evt":"feedback","name":"wash","state":"on"}"#,
    );
    // The flash is told nothing, so it stays a flash in the software.
    assert!(!got.contains("strobe"));
    // Beats are neither counted nor reported as the last message.
    let d = status().unwrap();
    assert_eq!((d.events, d.last_message), (2, Some(button("strobe"))));

    // The software goes away holding the button: it is released.
    host.sent.lock().unwrap().clear();
    drop(client);
    wait_for("the release", || {
        let sent = host.sent.lock().unwrap();
        sent.contains(&(dj.clone(), Command::WidgetRelease { id: FLASH }))
            .then_some(())
    });
    wait_for("disconnected", || status().filter(|d| !d.connected));
    manager.stop();
}

#[test]
fn learn_hears_a_button_of_the_software() {
    let port = TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut s = show(&[]);
    s.input_devices = vec![InputDeviceConfig {
        name: DEVICE.into(),
        kind: InputDeviceKind::Os2l { port },
        profile: None,
        feedback_active: None,
        feedback_inactive: None,
    }];
    let host = Arc::new(Host {
        show: Mutex::new(s),
        runtime: Mutex::new(RuntimeSnapshot::default()),
        now: AtomicU64::new(1_000),
        sent: Mutex::new(Vec::new()),
    });
    let manager = InputManager::start(host.clone(), Default::default()).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    manager.learn(Box::new(move |learned| {
        let _ = tx.send(learned);
    }));
    let mut client = wait_for("a connection", || {
        TcpStream::connect(("127.0.0.1", port)).ok()
    });
    // A beat is not a control: it is not learned.
    client
        .write_all(br#"{"evt":"beat","change":false,"pos":1,"bpm":120}{"evt":"btn","name":"fog","page":"fx","state":"on"}"#)
        .unwrap();
    let learned = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(learned.device, DEVICE);
    assert_eq!(
        learned.message,
        InputMessage::Os2lButton {
            name: "fog".into(),
            page: "fx".into()
        }
    );
    // The learned press is released after the mapping exists: that release
    // presses nothing. The next message does.
    host.show.lock().unwrap().input_mappings = vec![InputMapping {
        id: MappingId(1),
        device: DEVICE.into(),
        message: learned.message,
        target: InputTarget::Blackout,
    }];
    let fog =
        |state: &str| format!(r#"{{"evt":"btn","name":"fog","page":"fx","state":"{state}"}}"#);
    client.write_all(fog("off").as_bytes()).unwrap();
    client.write_all(fog("off").as_bytes()).unwrap();
    wait_for("the next press", || {
        (!host.sent.lock().unwrap().is_empty()).then_some(())
    });
    std::thread::sleep(Duration::from_millis(100));
    let commands: Vec<Command> = host
        .sent
        .lock()
        .unwrap()
        .iter()
        .map(|(_, c)| c.clone())
        .filter(|c| !matches!(c, Command::Os2lBeat { .. }))
        .collect();
    assert_eq!(commands, vec![Command::ToggleBlackout]);
    // The input is deleted while the software is connected: it is gone from
    // the list, and stays gone.
    host.show.lock().unwrap().input_devices.clear();
    let listed = || manager.statuses().iter().any(|d| d.name == DEVICE);
    wait_for("the input to go", || (!listed()).then_some(()));
    std::thread::sleep(Duration::from_millis(200));
    assert!(!listed());
}
