//! The thread of an Open DMX output runs the realtime hook first (SPEC §9.2:
//! a dedicated high-priority thread); other outputs keep normal priority.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use klight_engine_core::{Engine, EngineConfig};
use klight_io::{DeviceManager, FakeFactory, ManagerConfig};
use klight_model::{OutputAssignment, OutputKind, Show, Universe, UniverseId};

fn output(kind: OutputKind, serial: &str) -> Option<OutputAssignment> {
    Some(OutputAssignment {
        kind,
        serial_number: Some(serial.into()),
        port_hint: None,
        address: None,
        artnet_universe: None,
        refresh_hz: None,
        device_port: None,
    })
}

#[test]
fn only_open_dmx_threads_run_the_realtime_hook() {
    let show = Show {
        universes: vec![
            Universe {
                id: UniverseId(1),
                name: "Open DMX".into(),
                output: output(OutputKind::OpenDmx, "a"),
            },
            Universe {
                id: UniverseId(2),
                name: "Fake".into(),
                output: output(OutputKind::Fake, "b"),
            },
        ],
        ..Show::default()
    };
    let shared = Engine::new(show.clone(), EngineConfig::default()).shared();
    // The universe and the name of the thread each call ran on.
    type Calls = Arc<Mutex<Vec<(UniverseId, Option<String>)>>>;
    let seen: Calls = Arc::default();
    let hook_seen = seen.clone();
    // The fake factory makes a fake driver for any kind.
    let mut manager = DeviceManager::new(
        Arc::new(FakeFactory::default()),
        shared,
        ManagerConfig::default(),
    )
    .with_realtime_hook(Arc::new(move |u| {
        let name = std::thread::current().name().map(str::to_owned);
        hook_seen.lock().unwrap().push((u, name));
    }));
    manager.sync(&show);
    let deadline = Instant::now() + Duration::from_secs(2);
    while seen.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    // Give the other output time to (wrongly) run it too.
    std::thread::sleep(Duration::from_millis(100));
    manager.shutdown();
    assert_eq!(
        *seen.lock().unwrap(),
        vec![(UniverseId(1), Some("klight-out-1".to_string()))]
    );
}
