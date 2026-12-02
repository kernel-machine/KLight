//! Keys sent by clients, through the manager: only in Show mode, and never as
//! the answer to a pending MIDI learn.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use klight_input::{InputHost, InputManager};
use klight_model::input_map::{InputMapping, InputMessage, InputTarget, KEYBOARD_DEVICE};
use klight_model::vc::{ButtonAction, VirtualConsole, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const A: WidgetId = WidgetId(2);
const CLIENT: ClientId = ClientId(7);

struct Host {
    show: Show,
    runtime: Mutex<RuntimeSnapshot>,
    now: AtomicU64,
    sent: Mutex<Vec<Command>>,
}

impl InputHost for Host {
    fn show(&self) -> Arc<Show> {
        Arc::new(self.show.clone())
    }
    fn runtime(&self) -> Arc<RuntimeSnapshot> {
        Arc::new(self.runtime.lock().unwrap().clone())
    }
    fn submit(&self, _: CommandSource, command: Command) {
        self.sent.lock().unwrap().push(command);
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

fn host(mode: OperatingMode) -> Arc<Host> {
    let mut show = Show::new("t");
    show.virtual_console = VirtualConsole {
        widgets: vec![Widget {
            id: A,
            kind: WidgetKind::Button {
                action: ButtonAction::Flash,
            },
            props: WidgetProps::default(),
            function: Some(FunctionId(1)),
            children: Vec::new(),
        }],
    };
    show.input_mappings = vec![InputMapping {
        id: MappingId(1),
        device: KEYBOARD_DEVICE.into(),
        message: InputMessage::Key {
            code: "KeyG".into(),
            ctrl: false,
            shift: true,
            alt: false,
        },
        target: InputTarget::Widget { id: A },
    }];
    let mut rt = RuntimeSnapshot::default();
    rt.state.mode = mode;
    Arc::new(Host {
        show,
        runtime: Mutex::new(rt),
        now: AtomicU64::new(1),
        sent: Mutex::new(Vec::new()),
    })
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

fn key(manager: &InputManager, down: bool) {
    manager.key_input(CLIENT, "KeyG", [false, true, false], down);
}

#[test]
fn keys_do_nothing_outside_show_mode() {
    let host = host(OperatingMode::Design);
    let manager = InputManager::start(host.clone(), Default::default()).unwrap();
    key(&manager, true);
    key(&manager, false);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(*host.sent.lock().unwrap(), vec![]);
}

#[test]
fn a_key_held_when_show_mode_ends_is_still_released() {
    let host = host(OperatingMode::Show);
    let manager = InputManager::start(host.clone(), Default::default()).unwrap();
    key(&manager, true);
    wait_for("the press", || {
        (host.sent.lock().unwrap().len() == 1).then_some(())
    });
    host.runtime.lock().unwrap().state.mode = OperatingMode::Design;
    key(&manager, false);
    let sent = wait_for("the release", || {
        let s = host.sent.lock().unwrap();
        (s.len() == 2).then(|| s.clone())
    });
    assert_eq!(
        sent,
        vec![
            Command::WidgetPress { id: A },
            Command::WidgetRelease { id: A }
        ]
    );
}

#[test]
fn a_key_does_not_answer_a_midi_learn() {
    let host = host(OperatingMode::Show);
    let manager = InputManager::start(host.clone(), Default::default()).unwrap();
    let (tx, rx) = mpsc::channel();
    manager.learn(Box::new(move |l| {
        let _ = tx.send(l);
    }));
    key(&manager, true);
    key(&manager, false);
    // The key plays, and the learn is still waiting.
    wait_for("the key to play", || {
        (host.sent.lock().unwrap().len() == 2).then_some(())
    });
    assert!(rx.try_recv().is_err());
}
