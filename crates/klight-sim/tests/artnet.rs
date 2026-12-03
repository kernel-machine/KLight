//! End to end: a scene played by the engine leaves as Art-Net frames on UDP.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::net::UdpSocket;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use klight_engine_core::{Engine, EngineConfig, LoopHooks, MonotonicClock, TickLoop};
use klight_io::{
    DeviceManager, DriverError, DriverFactory, DriverState, ManagerConfig, OutputDriver,
    SystemFactory,
};
use klight_model::*;
use klight_sim::scenario::*;

/// Reads datagrams until one is an `ArtDmx` with channel 1 at full.
fn wait_for_lit_frame(node: &UdpSocket) -> Vec<u8> {
    let start = Instant::now();
    let mut buf = [0u8; 1024];
    loop {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "no lit Art-Net frame arrived"
        );
        let Ok(n) = node.recv(&mut buf) else { continue };
        if n == 530 && buf[18] == 255 {
            return buf[..n].to_vec();
        }
    }
}

#[test]
fn a_scene_is_sent_as_artdmx() {
    // The node: any UDP socket on the loopback.
    let node = UdpSocket::bind("127.0.0.1:0").unwrap();
    node.set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    let addr = node.local_addr().unwrap();

    let mut show = test_show();
    show.universes[0].output = Some(OutputAssignment {
        kind: OutputKind::ArtNet,
        serial_number: None,
        port_hint: None,
        address: Some(addr.to_string()),
        // Left out: universe 1 is Art-Net universe 0.
        artnet_universe: None,
        refresh_hz: None,
        device_port: None,
    });
    show.functions
        .push(scene(1, vec![explicit(fixture(DIM1), intensity(1.0))], 0));

    let engine = Engine::new(show.clone(), EngineConfig::default());
    let shared = engine.shared();
    let (tx, rx) = crossbeam_channel::bounded(1024);
    let (rtx, _rrx) = crossbeam_channel::bounded(1024);
    let tick = TickLoop::spawn(
        engine,
        Arc::new(MonotonicClock::new()),
        rx,
        rtx,
        LoopHooks::default(),
    )
    .unwrap();
    let mut manager = DeviceManager::new(
        Arc::new(SystemFactory::default()),
        shared,
        ManagerConfig::default(),
    );
    manager.sync(&show);
    tx.send(CommandEnvelope {
        id: 1,
        source: CommandSource::Internal,
        command: Command::StartFunction { id: FunctionId(1) },
    })
    .unwrap();

    let a = wait_for_lit_frame(&node);
    assert_eq!(&a[..8], b"Art-Net\0");
    assert_eq!(&a[8..10], &[0x00, 0x50], "ArtDmx");
    assert_eq!((a[14], a[15]), (0, 0), "port-address of universe 1");
    assert_eq!(&a[16..18], &[2, 0], "512 channels");
    assert_ne!(a[12], 0, "numbered frames");
    // Frames are repeated, with a new sequence number each.
    let b = wait_for_lit_frame(&node);
    assert_ne!(a[12], b[12]);

    manager.shutdown();
    drop(tick);
}

/// Counts the drivers the manager asks for.
struct CountingFactory {
    inner: SystemFactory,
    created: AtomicUsize,
}

impl DriverFactory for CountingFactory {
    fn create(&self, a: &OutputAssignment) -> Result<Box<dyn OutputDriver>, DriverError> {
        self.created.fetch_add(1, Ordering::SeqCst);
        self.inner.create(a)
    }
}

#[test]
fn an_invalid_address_from_a_show_file_is_reported_not_retried() {
    // A hand-edited show file: never checked by SetUniverseOutput.
    let mut show = test_show();
    show.universes[0].output = Some(OutputAssignment {
        kind: OutputKind::ArtNet,
        serial_number: None,
        port_hint: None,
        address: Some("node.local".into()),
        artnet_universe: None,
        refresh_hz: None,
        device_port: None,
    });
    let engine = Engine::new(show.clone(), EngineConfig::default());
    let factory = Arc::new(CountingFactory {
        inner: SystemFactory::default(),
        created: AtomicUsize::new(0),
    });
    let mut manager = DeviceManager::new(
        factory.clone(),
        engine.shared(),
        ManagerConfig {
            backoff_initial: Duration::from_millis(1),
            backoff_max: Duration::from_millis(2),
            ..ManagerConfig::default()
        },
    );
    manager.sync(&show);
    std::thread::sleep(Duration::from_millis(300));

    let status = manager.statuses().remove(0);
    assert_eq!(factory.created.load(Ordering::SeqCst), 1, "not retried");
    assert_eq!(status.driver.state, DriverState::Disconnected);
    let error = status.last_error.unwrap();
    assert!(error.contains("node.local"), "{error}");
    manager.shutdown();
}
