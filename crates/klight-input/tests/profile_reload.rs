//! Profiles replaced while the engine runs: the device is told again, or its
//! LEDs go dark when its profile is gone.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use klight_input::{
    profile_changes, ControllerProfile, InputHost, InputManager, ProfileChange, ProfileOrigin,
    ProfileSet,
};
use klight_model::input_map::{
    InputDeviceConfig, InputDeviceKind, InputMapping, InputMessage, InputTarget,
};
use klight_model::*;

const CLIENT: ClientId = ClientId(3);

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

fn device(profile: Option<&str>) -> InputDeviceConfig {
    InputDeviceConfig {
        name: "Pad".into(),
        kind: InputDeviceKind::Midi,
        profile: profile.map(String::from),
        feedback_active: None,
        feedback_inactive: None,
    }
}

fn on_off(off: u8) -> ControllerProfile {
    ControllerProfile::from_toml(&format!("name = \"p\"\nkind = \"on_off\"\noff = {off}\n"))
        .unwrap()
}

fn set_of(profiles: Vec<(&str, ControllerProfile)>) -> ProfileSet {
    let mut set = ProfileSet::default();
    set.extend(
        ProfileOrigin::User,
        profiles
            .into_iter()
            .map(|(id, p)| (id.to_owned(), p))
            .collect(),
    );
    set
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

fn start(initial: ProfileSet) -> (Arc<Host>, InputManager) {
    let mut show = Show::new("t");
    show.input_devices = vec![device(Some("p"))];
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
    let manager = InputManager::start(host.clone(), initial.profiles.clone()).unwrap();
    manager.set_profile_set(initial);
    // A remote client bridges the device, so feedback reaches the host.
    manager.bridge_input(CLIENT, "Pad", &[0x90, 40, 0]);
    (host, manager)
}

#[test]
fn a_changed_profile_is_sent_again() {
    let (host, manager) = start(set_of(vec![("p", on_off(5))]));
    wait_for_last(&host, &[0x90, 36, 5]);
    manager.set_profile_set(set_of(vec![("p", on_off(9))]));
    wait_for_last(&host, &[0x90, 36, 9]);
}

#[test]
fn a_removed_profile_darkens_its_leds() {
    let (host, manager) = start(set_of(vec![("p", on_off(5))]));
    wait_for_last(&host, &[0x90, 36, 5]);
    std::thread::sleep(Duration::from_millis(200));
    let before = host.sent.lock().unwrap().len();
    manager.set_profile_set(ProfileSet::default());
    // The LED is darkened with the profile that lit it (its "off" value).
    let until = Instant::now() + Duration::from_secs(10);
    while host.sent.lock().unwrap().len() == before {
        assert!(Instant::now() < until, "nothing was sent");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(host.sent.lock().unwrap()[before], vec![0x90, 36, 5]);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(host.sent.lock().unwrap().len(), before + 1, "darkened once");
}

#[test]
fn origins_follow_the_profiles() {
    let (_host, manager) = start(set_of(vec![("p", on_off(5))]));
    assert_eq!(manager.profile_origin("p"), ProfileOrigin::User);
}

#[test]
fn only_devices_using_a_changed_profile_are_affected() {
    let old: BTreeMap<_, _> = [("a".to_owned(), on_off(1)), ("b".to_owned(), on_off(1))].into();
    let new: BTreeMap<_, _> = [("a".to_owned(), on_off(2)), ("b".to_owned(), on_off(1))].into();
    let mut using_a = device(Some("a"));
    using_a.name = "A".into();
    let mut using_b = device(Some("b"));
    using_b.name = "B".into();
    let none = device(None);
    let changes = profile_changes(&old, &new, &[using_a, using_b, none]);
    assert_eq!(changes, vec![("A".to_owned(), ProfileChange::Resync)]);
    let gone = profile_changes(&old, &BTreeMap::new(), &[device(Some("a"))]);
    assert_eq!(
        gone,
        vec![("Pad".to_owned(), ProfileChange::Gone(on_off(1)))]
    );
}

#[test]
fn a_user_profile_replaces_the_shipped_one_with_the_same_id() {
    let dir = |name: &str, body: &str| -> PathBuf {
        let d = std::env::temp_dir().join(format!("klight-set-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("pad.toml"), body).unwrap();
        d
    };
    let builtin = dir("builtin", "name = \"Shipped\"\nkind = \"none\"\n");
    let user = dir("user", "name = \"Mine\"\nkind = \"on_off\"\n");
    let missing = std::env::temp_dir().join("klight-set-none");
    let set = ProfileSet::load(&missing, &builtin, Some(&user));
    assert_eq!(set.profiles["pad"].name, "Mine");
    assert_eq!(set.origins["pad"], ProfileOrigin::User);
    let set = ProfileSet::load(&missing, &builtin, None);
    assert_eq!(set.profiles["pad"].name, "Shipped");
    assert_eq!(set.origins["pad"], ProfileOrigin::Builtin);
    let _ = std::fs::remove_dir_all(&builtin);
    let _ = std::fs::remove_dir_all(&user);
}
