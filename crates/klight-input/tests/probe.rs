//! The profile wizard sets LEDs by hand: its bytes go out as they are, normal
//! feedback leaves the device alone meanwhile, and the device is brought up to
//! date afterwards.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use klight_input::{
    validate_probe, ControllerProfile, InputHost, InputManager, ProfileOrigin, ProfileSet,
};
use klight_model::input_map::{
    InputDeviceConfig, InputDeviceKind, InputMapping, InputMessage, InputTarget,
};
use klight_model::*;

struct Host {
    show: Show,
    sent: Mutex<Vec<Vec<u8>>>,
}

impl InputHost for Host {
    fn show(&self) -> Arc<Show> {
        Arc::new(self.show.clone())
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
    fn fader_levels(&self) -> Vec<(klight_model::WidgetId, f32)> {
        Vec::new()
    }
    fn send_bridge(&self, _: ClientId, _: &str, bytes: Vec<u8>) {
        self.sent.lock().unwrap().push(bytes);
    }
}

fn set(off: u8) -> ProfileSet {
    let p =
        ControllerProfile::from_toml(&format!("name = \"p\"\nkind = \"on_off\"\noff = {off}\n"))
            .unwrap();
    let mut set = ProfileSet::default();
    set.extend(ProfileOrigin::User, [("p".to_owned(), p)].into());
    set
}

fn start() -> (Arc<Host>, InputManager) {
    let mut show = Show::new("t");
    show.input_devices = vec![InputDeviceConfig {
        name: "Pad".into(),
        kind: InputDeviceKind::Midi,
        profile: Some("p".into()),
        feedback_active: None,
        feedback_inactive: None,
    }];
    show.input_mappings = vec![InputMapping {
        id: MappingId(1),
        device: "Pad".into(),
        message: InputMessage::MidiNote {
            channel: 0,
            note: 36,
        },
        target: InputTarget::Blackout,
    }];
    let host = Arc::new(Host {
        show,
        sent: Mutex::new(Vec::new()),
    });
    let manager = InputManager::start(host.clone(), set(5).profiles).unwrap();
    manager.set_profile_set(set(5));
    manager.bridge_input(ClientId(3), "Pad", &[0x90, 40, 0]);
    (host, manager)
}

fn wait_for_last(host: &Host, expected: &[u8]) {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        if host
            .sent
            .lock()
            .unwrap()
            .last()
            .is_some_and(|b| b == expected)
        {
            return;
        }
        assert!(
            Instant::now() < until,
            "timed out waiting for {expected:?}, sent {:?}",
            host.sent.lock().unwrap()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn only_short_plain_messages_may_be_probed() {
    for ok in [
        vec![0x90, 11, 127],
        vec![0x9F, 0, 0],
        vec![0xB0, 7, 100],
        vec![
            0xF0, 0x00, 0x20, 0x29, 0x02, 0x0C, 0x03, 0x03, 11, 0, 127, 0, 0xF7,
        ],
    ] {
        assert!(validate_probe(&ok).is_ok(), "{ok:?}");
    }
    let mut long = vec![0xF0];
    long.extend([1u8; 63]);
    long.push(0xF7);
    assert!(validate_probe(&long).is_err(), "65 bytes");
    long.remove(1);
    assert!(validate_probe(&long).is_ok(), "64 bytes");
    for bad in [
        vec![],
        vec![0x90, 11],
        vec![0x90, 11, 200],
        vec![0x80, 11, 0],
        vec![0xC0, 5],
        vec![0xFF],
        vec![0x90, 11, 1, 0x90, 12, 1],
        vec![0xF0, 0x7F],
        vec![0xF0, 0x80, 0xF7],
        vec![0xF0, 0x01, 0xF7, 0x90, 1, 1],
    ] {
        assert!(validate_probe(&bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_probe_pauses_feedback_until_it_ends() {
    let (host, manager) = start();
    wait_for_last(&host, &[0x90, 36, 5]);
    manager.probe("Pad", vec![0x90, 40, 7]).unwrap();
    wait_for_last(&host, &[0x90, 40, 7]);
    // A change that feedback would send at once is held back.
    manager.set_profile_set(set(9));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(host.sent.lock().unwrap().last().unwrap(), &[0x90, 40, 7]);
    manager.probe_end("Pad");
    wait_for_last(&host, &[0x90, 36, 9]);
}

#[test]
fn a_probe_nobody_ended_times_out() {
    let (host, manager) = start();
    manager.set_probe_timeout(Duration::from_millis(250));
    wait_for_last(&host, &[0x90, 36, 5]);
    manager.probe("Pad", vec![0x90, 40, 7]).unwrap();
    wait_for_last(&host, &[0x90, 40, 7]);
    manager.set_profile_set(set(9));
    wait_for_last(&host, &[0x90, 36, 9]);
}

#[test]
fn a_refused_probe_sends_nothing() {
    let (host, manager) = start();
    wait_for_last(&host, &[0x90, 36, 5]);
    let before = host.sent.lock().unwrap().len();
    assert!(manager.probe("Pad", vec![0xC0, 1]).is_err());
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(host.sent.lock().unwrap().len(), before);
}
