#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, RwLock};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use klight_api::*;
use klight_engine_core::{Engine, EngineConfig, MonotonicClock, TickLoop};
use klight_model::*;
use tokio_tungstenite::tungstenite::Message;

async fn next_msg<S>(ws: &mut S) -> ServerMessage
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        let m = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("timeout")
            .unwrap()
            .unwrap();
        if let Message::Text(t) = m {
            return serde_json::from_str(t.as_str()).unwrap();
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn connect_command_ack_and_updates() {
    let mut show = Show::new("api");
    show.universes.push(Universe {
        id: UniverseId(1),
        name: "U1".into(),
        output: None,
    });
    let engine = Engine::new(show, EngineConfig::default());
    let shared = engine.shared();
    let (ctx, crx) = crossbeam_channel::bounded(64);
    let (rtx, rrx) = crossbeam_channel::bounded(64);
    let tick = TickLoop::spawn(
        engine,
        Arc::new(MonotonicClock::new()),
        crx,
        rtx,
        Default::default(),
    )
    .unwrap();
    let config = ApiConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        static_dir: None,
        tokens: vec![],
        local_permission: Permission::Full,
        keep_backups: 10,
        transaction_lock: Arc::new(std::sync::Mutex::new(())),
        library: Arc::new(klight_api::LiveLibrary::empty()),
        settings: Arc::default(),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
        crash_dir: None,
        log_dir: None,
        crash_count: Arc::default(),
    };
    let hooks = ApiHooks {
        status: Arc::new(SystemStatus::default),
        midi_in: None,
        key_in: None,
        learn: None,
        ports: None,
        artnet_nodes: None,
        input_profiles: None,
        user_profiles: None,
        probe: None,
        probe_end: None,
        takeovers: None,
        sandbox: None,
    };
    let server = serve(config, shared, ctx, rrx, hooks).await.unwrap();
    let url = format!("ws://{}/ws", server.local_addr);
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();

    ws.send(Message::Text(r#"{"type":"hello","name":"test"}"#.into()))
        .await
        .unwrap();
    assert!(matches!(
        next_msg(&mut ws).await,
        ServerMessage::Welcome {
            permission: Permission::Full,
            ..
        }
    ));
    let ServerMessage::Snapshot { seq, show, .. } = next_msg(&mut ws).await else {
        panic!("expected snapshot")
    };
    assert_eq!(seq, 1);
    assert_eq!(show.name, "api");

    // Malformed input is reported, not fatal.
    ws.send(Message::Text("{not json".into())).await.unwrap();
    assert!(matches!(
        next_msg(&mut ws).await,
        ServerMessage::Error {
            error: ApiError::Malformed { .. },
            ..
        }
    ));

    let cmd = ClientMessage::Command {
        id: 42,
        command: Command::SetGrandMaster { level: 0.5 },
    };
    ws.send(Message::Text(serde_json::to_string(&cmd).unwrap().into()))
        .await
        .unwrap();
    let mut got_ack = false;
    let mut got_runtime = false;
    for _ in 0..20 {
        match next_msg(&mut ws).await {
            ServerMessage::Ack { id: 42, .. } => got_ack = true,
            ServerMessage::Runtime { runtime, .. }
                if (runtime.state.grand_master - 0.5).abs() < 1e-6 =>
            {
                got_runtime = true
            }
            _ => {}
        }
        if got_ack && got_runtime {
            break;
        }
    }
    assert!(got_ack && got_runtime);

    // Typed command error.
    let cmd = ClientMessage::Command {
        id: 43,
        command: Command::StartFunction { id: FunctionId(9) },
    };
    ws.send(Message::Text(serde_json::to_string(&cmd).unwrap().into()))
        .await
        .unwrap();
    loop {
        if let ServerMessage::Error {
            id: Some(43),
            error: ApiError::Command { .. },
            ..
        } = next_msg(&mut ws).await
        {
            break;
        }
    }

    // DMX monitor.
    ws.send(Message::Text(
        r#"{"type":"subscribe_dmx","universes":[1]}"#.into(),
    ))
    .await
    .unwrap();
    loop {
        if let ServerMessage::Dmx { data, .. } = next_msg(&mut ws).await {
            assert_eq!(data.len(), 512);
            break;
        }
    }
    drop(ws);
    server.shutdown().await;
    tick.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_levels_below_channel_faders_are_sent_to_clients() {
    use klight_model::vc::{
        ChannelBinding, SliderMode, VirtualConsole, Widget, WidgetKind, WidgetProps,
    };
    let mut show = Show::new("api");
    show.universes.push(Universe {
        id: UniverseId(1),
        name: "U1".into(),
        output: None,
    });
    show.virtual_console = VirtualConsole {
        widgets: vec![Widget {
            id: WidgetId(4),
            kind: WidgetKind::Slider {
                mode: SliderMode::Channel,
            },
            props: WidgetProps {
                channel: Some(ChannelBinding::Raw {
                    universe: UniverseId(1),
                    address: 1,
                }),
                ..WidgetProps::default()
            },
            function: None,
            children: Vec::new(),
        }],
    };
    let engine = Engine::new(show, EngineConfig::default());
    let shared = engine.shared();
    let (ctx, crx) = crossbeam_channel::bounded(64);
    let (rtx, rrx) = crossbeam_channel::bounded(64);
    let _tick = TickLoop::spawn(
        engine,
        Arc::new(MonotonicClock::new()),
        crx,
        rtx,
        Default::default(),
    )
    .unwrap();
    let config = ApiConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        static_dir: None,
        tokens: vec![],
        local_permission: Permission::Full,
        keep_backups: 10,
        transaction_lock: Arc::new(std::sync::Mutex::new(())),
        library: Arc::new(klight_api::LiveLibrary::empty()),
        settings: Arc::default(),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
        crash_dir: None,
        log_dir: None,
        crash_count: Arc::default(),
    };
    let hooks = ApiHooks {
        status: Arc::new(SystemStatus::default),
        midi_in: None,
        key_in: None,
        learn: None,
        ports: None,
        artnet_nodes: None,
        input_profiles: None,
        user_profiles: None,
        probe: None,
        probe_end: None,
        takeovers: None,
        sandbox: None,
    };
    let server = serve(config, shared, ctx, rrx, hooks).await.unwrap();
    let url = format!("ws://{}/ws", server.local_addr);
    // A client that connects after nothing has changed still learns them.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    ws.send(Message::Text(r#"{"type":"hello","name":"test"}"#.into()))
        .await
        .unwrap();
    let levels = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let ServerMessage::FaderLevels { levels, .. } = next_msg(&mut ws).await {
                return levels;
            }
        }
    })
    .await
    .expect("no fader levels");
    assert_eq!(
        levels,
        vec![FaderLevel {
            widget: WidgetId(4),
            level: 0.0
        }]
    );
    drop(ws);
    server.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn takeovers_are_sent_as_soon_as_they_change() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let engine = Engine::new(Show::new("api"), EngineConfig::default());
    let shared = engine.shared();
    let (ctx, crx) = crossbeam_channel::bounded(64);
    let (rtx, rrx) = crossbeam_channel::bounded(64);
    let _tick = TickLoop::spawn(
        engine,
        Arc::new(MonotonicClock::new()),
        crx,
        rtx,
        Default::default(),
    )
    .unwrap();
    let config = ApiConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        static_dir: None,
        tokens: vec![],
        local_permission: Permission::Full,
        keep_backups: 10,
        transaction_lock: Arc::new(std::sync::Mutex::new(())),
        library: Arc::new(klight_api::LiveLibrary::empty()),
        settings: Arc::default(),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
        crash_dir: None,
        log_dir: None,
        crash_count: Arc::default(),
    };
    let waiting = Arc::new(AtomicBool::new(false));
    let hooks = ApiHooks {
        status: Arc::new(SystemStatus::default),
        midi_in: None,
        key_in: None,
        learn: None,
        ports: None,
        artnet_nodes: None,
        input_profiles: None,
        user_profiles: None,
        probe: None,
        probe_end: None,
        sandbox: None,
        takeovers: Some({
            let waiting = waiting.clone();
            Arc::new(move || {
                if waiting.load(Ordering::SeqCst) {
                    vec![TakeoverInfo {
                        widget: WidgetId(7),
                        physical: 0.25,
                    }]
                } else {
                    Vec::new()
                }
            })
        }),
    };
    let server = serve(config, shared, ctx, rrx, hooks).await.unwrap();
    let url = format!("ws://{}/ws", server.local_addr);
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    ws.send(Message::Text(r#"{"type":"hello","name":"test"}"#.into()))
        .await
        .unwrap();
    // Only a client the server has registered is pushed changes, and the
    // snapshot says it is: a change before that would only be in the snapshot.
    while !matches!(next_msg(&mut ws).await, ServerMessage::Snapshot { .. }) {}

    // Far sooner than the half-second status: the change is pushed.
    async fn status_with<S>(ws: &mut S, expected: usize) -> Vec<TakeoverInfo>
    where
        S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
    {
        tokio::time::timeout(Duration::from_millis(300), async {
            loop {
                if let ServerMessage::Status { status, .. } = next_msg(ws).await {
                    if status.takeovers.len() == expected {
                        return status.takeovers;
                    }
                }
            }
        })
        .await
        .expect("status not pushed in time")
    }
    waiting.store(true, Ordering::SeqCst);
    let on = status_with(&mut ws, 1).await;
    assert_eq!(on[0].widget, WidgetId(7));
    assert!((on[0].physical - 0.25).abs() < 1e-6);
    waiting.store(false, Ordering::SeqCst);
    assert!(status_with(&mut ws, 0).await.is_empty());
}

/// A client that holds a key and drops off the network never lets it go:
/// the server releases what it held when the connection ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn keys_held_by_a_client_are_released_when_it_disconnects() {
    use std::sync::Mutex;
    let engine = Engine::new(Show::new("api"), EngineConfig::default());
    let shared = engine.shared();
    let (ctx, crx) = crossbeam_channel::bounded(64);
    let (rtx, rrx) = crossbeam_channel::bounded(64);
    let _tick = TickLoop::spawn(
        engine,
        Arc::new(MonotonicClock::new()),
        crx,
        rtx,
        Default::default(),
    )
    .unwrap();
    let config = ApiConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        static_dir: None,
        tokens: vec![],
        local_permission: Permission::Full,
        keep_backups: 10,
        transaction_lock: Arc::new(std::sync::Mutex::new(())),
        library: Arc::new(klight_api::LiveLibrary::empty()),
        settings: Arc::default(),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
        crash_dir: None,
        log_dir: None,
        crash_count: Arc::default(),
    };
    type Seen = Vec<(String, [bool; 3], bool)>;
    let seen: Arc<Mutex<Seen>> = Arc::default();
    let hooks = ApiHooks {
        status: Arc::new(SystemStatus::default),
        midi_in: None,
        key_in: Some({
            let seen = seen.clone();
            Arc::new(move |_, code: &str, mods, down| {
                seen.lock().unwrap().push((code.to_owned(), mods, down));
            })
        }),
        learn: None,
        ports: None,
        artnet_nodes: None,
        input_profiles: None,
        user_profiles: None,
        probe: None,
        probe_end: None,
        takeovers: None,
        sandbox: None,
    };
    let server = serve(config, shared, ctx, rrx, hooks).await.unwrap();
    let url = format!("ws://{}/ws", server.local_addr);
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    ws.send(Message::Text(r#"{"type":"hello","name":"test"}"#.into()))
        .await
        .unwrap();
    for text in [
        r#"{"type":"key_in","code":"KeyG","ctrl":false,"shift":true,"alt":false,"down":true}"#,
        r#"{"type":"key_in","code":"KeyH","ctrl":false,"shift":false,"alt":false,"down":true}"#,
        r#"{"type":"key_in","code":"KeyH","ctrl":false,"shift":false,"alt":false,"down":false}"#,
    ] {
        ws.send(Message::Text(text.into())).await.unwrap();
    }
    // Close cleanly: dropping a socket with unread server data makes TCP send
    // a RST, which can discard the keys still in flight.
    ws.close(None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while seen.lock().unwrap().len() < 4 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the held key was not released");
    // Only KeyG was still held: it goes up with the modifiers it went down with.
    assert_eq!(
        seen.lock().unwrap().last(),
        Some(&("KeyG".to_owned(), [false, true, false], false))
    );
    server.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_code_held_with_two_sets_of_modifiers_is_released_twice() {
    use std::sync::Mutex;
    let engine = Engine::new(Show::new("api"), EngineConfig::default());
    let shared = engine.shared();
    let (ctx, crx) = crossbeam_channel::bounded(64);
    let (rtx, rrx) = crossbeam_channel::bounded(64);
    let _tick = TickLoop::spawn(
        engine,
        Arc::new(MonotonicClock::new()),
        crx,
        rtx,
        Default::default(),
    )
    .unwrap();
    let config = ApiConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        static_dir: None,
        tokens: vec![],
        local_permission: Permission::Full,
        keep_backups: 10,
        transaction_lock: Arc::new(std::sync::Mutex::new(())),
        library: Arc::new(klight_api::LiveLibrary::empty()),
        settings: Arc::default(),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
        crash_dir: None,
        log_dir: None,
        crash_count: Arc::default(),
    };
    type Seen = Vec<(String, [bool; 3], bool)>;
    let seen: Arc<Mutex<Seen>> = Arc::default();
    let hooks = ApiHooks {
        status: Arc::new(SystemStatus::default),
        midi_in: None,
        key_in: Some({
            let seen = seen.clone();
            Arc::new(move |_, code: &str, mods, down| {
                seen.lock().unwrap().push((code.to_owned(), mods, down));
            })
        }),
        learn: None,
        ports: None,
        artnet_nodes: None,
        input_profiles: None,
        user_profiles: None,
        probe: None,
        probe_end: None,
        takeovers: None,
        sandbox: None,
    };
    let server = serve(config, shared, ctx, rrx, hooks).await.unwrap();
    let url = format!("ws://{}/ws", server.local_addr);
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    ws.send(Message::Text(r#"{"type":"hello","name":"test"}"#.into()))
        .await
        .unwrap();
    // `KeyG` and `Shift+KeyG` are two keys (SPEC §10.4); a code that is no
    // key is not forwarded, nor kept.
    let junk = format!(
        r#"{{"type":"key_in","code":"{}","ctrl":false,"shift":false,"alt":false,"down":true}}"#,
        "x".repeat(1000)
    );
    for text in [
        r#"{"type":"key_in","code":"KeyG","ctrl":false,"shift":true,"alt":false,"down":true}"#,
        r#"{"type":"key_in","code":"KeyG","ctrl":false,"shift":false,"alt":false,"down":true}"#,
        junk.as_str(),
    ] {
        ws.send(Message::Text(text.into())).await.unwrap();
    }
    ws.close(None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while seen.lock().unwrap().len() < 4 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the held key was not released");
    tokio::time::sleep(Duration::from_millis(100)).await;
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 4, "{seen:?}");
    for mods in [[false, true, false], [false, false, false]] {
        assert!(
            seen.contains(&("KeyG".to_owned(), mods, false)),
            "{mods:?} not released: {seen:?}"
        );
    }
    server.shutdown().await;
}

/// The profile wizard's probe reaches the hook, reports a refusal of the hook, and ends when the client goes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn probes_are_forwarded_and_ended_when_the_client_goes() {
    use std::sync::Mutex;
    let engine = Engine::new(Show::new("api"), EngineConfig::default());
    let shared = engine.shared();
    let (ctx, crx) = crossbeam_channel::bounded(64);
    let (rtx, rrx) = crossbeam_channel::bounded(64);
    let _tick = TickLoop::spawn(
        engine,
        Arc::new(MonotonicClock::new()),
        crx,
        rtx,
        Default::default(),
    )
    .unwrap();
    let config = ApiConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        static_dir: None,
        tokens: vec![],
        local_permission: Permission::Full,
        keep_backups: 10,
        transaction_lock: Arc::new(std::sync::Mutex::new(())),
        library: Arc::new(klight_api::LiveLibrary::empty()),
        settings: Arc::default(),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
        crash_dir: None,
        log_dir: None,
        crash_count: Arc::default(),
    };
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let hooks = ApiHooks {
        status: Arc::new(SystemStatus::default),
        midi_in: None,
        key_in: None,
        learn: None,
        ports: None,
        artnet_nodes: None,
        input_profiles: None,
        user_profiles: None,
        probe: Some({
            let log = log.clone();
            Arc::new(move |device: &str, probe: ProfileProbe| {
                let ProfileProbe::Value { value, .. } = probe else {
                    return Err("not a value".to_owned());
                };
                log.lock().unwrap().push(format!("probe {device} {value}"));
                Ok(())
            })
        }),
        probe_end: Some({
            let log = log.clone();
            Arc::new(move |device: &str| log.lock().unwrap().push(format!("end {device}")))
        }),
        takeovers: None,
        sandbox: None,
    };
    let server = serve(config, shared, ctx, rrx, hooks).await.unwrap();
    let url = format!("ws://{}/ws", server.local_addr);
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    ws.send(Message::Text(r#"{"type":"hello","name":"test"}"#.into()))
        .await
        .unwrap();
    ws.send(Message::Text(
        r#"{"type":"profile_probe","id":1,"device":"Pad","probe":{"type":"value","message":{"type":"midi_note","channel":0,"note":11},"value":127}}"#.into(),
    ))
    .await
    .unwrap();
    // A refusal of the hook comes back as an error.
    ws.send(Message::Text(
        r##"{"type":"profile_probe","id":2,"device":"Pad","probe":{"type":"preview","request":{"draft":{"name":"","source":null,"tested_on_hardware":false,"kind":"none","simple_leds":[],"inactive_brightness":0.2},"message":{"type":"midi_note","channel":0,"note":11},"state":"active","color":"#ff0000"}}}"##.into(),
    ))
    .await
    .unwrap();
    // Each probe is answered with its id: an ack, or the refusal of the hook.
    let (acked, error) = tokio::time::timeout(Duration::from_secs(5), async {
        let mut acked = None;
        loop {
            match next_msg(&mut ws).await {
                ServerMessage::Ack { id, .. } => acked = Some(id),
                ServerMessage::Error { id, error, .. } => return (acked, (id, error)),
                _ => {}
            }
        }
    })
    .await
    .expect("no error");
    assert_eq!(acked, Some(1));
    assert_eq!(error.0, Some(2));
    assert!(matches!(error.1, ApiError::Malformed { .. }), "{error:?}");
    // An explicit end is passed on once; the disconnect has nothing left to end.
    ws.send(Message::Text(
        r#"{"type":"profile_probe_end","device":"Pad"}"#.into(),
    ))
    .await
    .unwrap();
    ws.send(Message::Text(
        r#"{"type":"profile_probe","id":3,"device":"Other","probe":{"type":"value","message":{"type":"midi_note","channel":0,"note":11},"value":1}}"#.into(),
    ))
    .await
    .unwrap();
    ws.close(None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while log.lock().unwrap().len() < 4 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the probes were not ended");
    assert_eq!(
        *log.lock().unwrap(),
        vec![
            "probe Pad 127".to_owned(),
            "end Pad".to_owned(),
            "probe Other 1".to_owned(),
            "end Other".to_owned(),
        ]
    );
    server.shutdown().await;
}

/// A stand-in for the host of a sandbox: the second engine is real, what the
/// server does with it is what is tested.
struct FakeSandbox {
    owner: std::sync::Mutex<Option<ClientId>>,
    shared: Arc<klight_engine_core::EngineShared>,
    results: crossbeam_channel::Sender<CommandResult>,
    submitted: std::sync::Mutex<Vec<Command>>,
}

impl SandboxControl for FakeSandbox {
    fn status(&self) -> SandboxStatus {
        let owner = *self.owner.lock().unwrap();
        SandboxStatus {
            open: owner.is_some(),
            owner,
            ..SandboxStatus::default()
        }
    }
    fn owner_view(&self) -> Option<(ClientId, Arc<klight_engine_core::EngineShared>)> {
        let owner = (*self.owner.lock().unwrap())?;
        Some((owner, self.shared.clone()))
    }
    fn enter(&self, client: ClientId, _remote: bool, _pin: Option<&str>) -> Result<(), ApiError> {
        *self.owner.lock().unwrap() = Some(client);
        Ok(())
    }
    fn submit(&self, env: CommandEnvelope) -> Result<(), ApiError> {
        self.submitted.lock().unwrap().push(env.command);
        let _ = self.results.send(CommandResult {
            id: env.id,
            source: env.source,
            result: Ok(CommandOutcome {
                warnings: Vec::new(),
                show_seq: 0,
            }),
        });
        Ok(())
    }
    fn commit(&self, _: ClientId, _: u64) -> Result<CommandEnvelope, ApiError> {
        Err(ApiError::Forbidden)
    }
    fn abort_commit(&self, _: ClientId) {}
    fn discard(&self, _: ClientId, _: bool) -> Result<(), ApiError> {
        *self.owner.lock().unwrap() = None;
        Ok(())
    }
    fn take_over(&self, client: ClientId, orphaned: bool) -> Result<(), ApiError> {
        if !orphaned {
            return Err(ApiError::Forbidden);
        }
        *self.owner.lock().unwrap() = Some(client);
        Ok(())
    }
    fn restore(&self, _: ClientId) -> Result<(), ApiError> {
        Err(ApiError::Forbidden)
    }
    fn dismiss_restore(&self) {}
    fn result(&self, _: &CommandResult) {}
    fn learn(&self, _: ClientId) {}
    fn learn_end(&self) {}
    fn client_gone(&self, _: ClientId) {}
}

async fn connect(
    url: &str,
) -> (
    impl StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
        + SinkExt<Message, Error = tokio_tungstenite::tungstenite::Error>
        + Unpin,
    ClientId,
) {
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    ws.send(Message::Text(r#"{"type":"hello","name":"test"}"#.into()))
        .await
        .unwrap();
    let ServerMessage::Welcome { client, .. } = next_msg(&mut ws).await else {
        panic!("expected welcome")
    };
    assert!(matches!(
        next_msg(&mut ws).await,
        ServerMessage::Snapshot { .. }
    ));
    (ws, client)
}

async fn send_text<S: SinkExt<Message> + Unpin>(ws: &mut S, text: &str) {
    let _ = ws.send(Message::Text(text.to_owned().into())).await;
}

async fn first_dmx_byte<S>(ws: &mut S) -> u8
where
    S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        if let ServerMessage::Dmx { data, .. } = next_msg(ws).await {
            return data[0];
        }
    }
}

/// SPEC §8.5: the owner of a sandbox works in it, sees its show and its
/// frames (the stage on request); everyone else stays on the live.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_owner_of_a_sandbox_works_in_it_and_the_others_stay_on_the_live() {
    let show = |name: &str| {
        let mut s = Show::new(name);
        s.universes.push(Universe {
            id: UniverseId(1),
            name: "U1".into(),
            output: None,
        });
        s
    };
    let live = Engine::new(show("live"), EngineConfig::default());
    let sandbox = Engine::new(show("sandbox"), EngineConfig::default());
    let (live_shared, sandbox_shared) = (live.shared(), sandbox.shared());
    let (ctx, crx) = crossbeam_channel::bounded(64);
    let (rtx, rrx) = crossbeam_channel::bounded(64);
    let (sctx, scrx) = crossbeam_channel::bounded(64);
    let (srtx, _srrx) = crossbeam_channel::bounded(64);
    let clock = Arc::new(MonotonicClock::new());
    let _live_tick =
        TickLoop::spawn(live, clock.clone(), crx, rtx.clone(), Default::default()).unwrap();
    let _sandbox_tick = TickLoop::spawn(sandbox, clock, scrx, srtx, Default::default()).unwrap();
    // The sandbox shows something the live does not.
    sctx.send(CommandEnvelope {
        id: 1,
        source: CommandSource::Internal,
        command: Command::SetChannel {
            universe: UniverseId(1),
            address: 1,
            value: Some(200),
        },
    })
    .unwrap();
    let fake = Arc::new(FakeSandbox {
        owner: Default::default(),
        shared: sandbox_shared,
        results: rtx,
        submitted: Default::default(),
    });
    let config = ApiConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        static_dir: None,
        tokens: vec![],
        local_permission: Permission::Full,
        library: Arc::new(klight_api::LiveLibrary::empty()),
        settings: Arc::default(),
        keep_backups: 10,
        transaction_lock: Arc::new(std::sync::Mutex::new(())),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
        crash_dir: None,
        log_dir: None,
        crash_count: Arc::default(),
    };
    let hooks = ApiHooks {
        status: Arc::new(SystemStatus::default),
        midi_in: None,
        key_in: None,
        learn: None,
        ports: None,
        artnet_nodes: None,
        input_profiles: None,
        user_profiles: None,
        probe: None,
        probe_end: None,
        takeovers: None,
        sandbox: Some(fake.clone()),
    };
    let server = serve(config, live_shared.clone(), ctx, rrx, hooks)
        .await
        .unwrap();
    let url = format!("ws://{}/ws", server.local_addr);
    let (mut a, _a_id) = connect(&url).await;
    let (mut b, _b_id) = connect(&url).await;

    send_text(&mut a, r#"{"type":"sandbox_enter","id":5}"#).await;
    // The request is answered, and the owner is given the sandbox in full; the other client is not.
    let (mut acked, mut seen) = (false, false);
    while !(acked && seen) {
        match next_msg(&mut a).await {
            ServerMessage::Ack { id: 5, .. } => acked = true,
            ServerMessage::Snapshot { show, .. } => {
                assert_eq!(show.name, "sandbox");
                seen = true;
            }
            _ => {}
        }
    }
    // The status tells everyone a sandbox is open.
    loop {
        if let ServerMessage::Status { status, .. } = next_msg(&mut b).await {
            if status.sandbox.open {
                assert!(!status.sandbox.orphaned);
                break;
            }
        }
    }
    // The owner's commands go to the sandbox, the others' to the live.
    send_text(
        &mut a,
        r#"{"type":"command","id":7,"command":{"type":"set_show_name","name":"edited"}}"#,
    )
    .await;
    loop {
        if let ServerMessage::Ack { id: 7, .. } = next_msg(&mut a).await {
            break;
        }
    }
    assert_eq!(
        *fake.submitted.lock().unwrap(),
        vec![Command::SetShowName {
            name: "edited".into()
        }]
    );
    // The master controls always reach the live, also from the owner (SPEC
    // §13): the blackout is on the live, and the sandbox never saw it.
    send_text(
        &mut a,
        r#"{"type":"command","id":9,"command":{"type":"set_blackout","on":true}}"#,
    )
    .await;
    loop {
        if let ServerMessage::Ack { id: 9, .. } = next_msg(&mut a).await {
            break;
        }
    }
    assert_eq!(
        fake.submitted.lock().unwrap().len(),
        1,
        "not in the sandbox"
    );
    // The ack leaves when the command is applied; the snapshot is published
    // at the end of that same tick, so it may land a moment later.
    tokio::time::timeout(Duration::from_secs(5), async {
        while !live_shared.snapshot.load().state.blackout {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the live is in blackout");
    send_text(
        &mut b,
        r#"{"type":"command","id":8,"command":{"type":"set_grand_master","level":0.5}}"#,
    )
    .await;
    loop {
        if let ServerMessage::Ack { id: 8, .. } = next_msg(&mut b).await {
            break;
        }
    }
    assert_eq!(
        fake.submitted.lock().unwrap().len(),
        1,
        "B stayed on the live"
    );
    // *Stop all* of the owner stops the sandbox, never the stage (SPEC §8.5).
    send_text(
        &mut a,
        r#"{"type":"command","id":10,"command":{"type":"stop_all"}}"#,
    )
    .await;
    loop {
        if let ServerMessage::Ack { id: 10, .. } = next_msg(&mut a).await {
            break;
        }
    }
    assert_eq!(
        fake.submitted.lock().unwrap().last(),
        Some(&Command::StopAll),
        "in the sandbox"
    );
    // Frames: the sandbox for its owner by default, the stage on request.
    send_text(&mut a, r#"{"type":"subscribe_dmx","universes":[1]}"#).await;
    send_text(&mut b, r#"{"type":"subscribe_dmx","universes":[1]}"#).await;
    assert_eq!(first_dmx_byte(&mut a).await, 200);
    assert_eq!(first_dmx_byte(&mut b).await, 0);
    send_text(
        &mut a,
        r#"{"type":"subscribe_dmx","universes":[1],"live":true}"#,
    )
    .await;
    // Frames of the sandbox may still be on their way.
    let mut stage = 200;
    for _ in 0..20 {
        stage = first_dmx_byte(&mut a).await;
        if stage == 0 {
            break;
        }
    }
    assert_eq!(stage, 0);

    // A monitor window of its own follows the sandbox of whoever has it open
    // (SPEC §8.5): it is given the sandbox in full and its frames.
    send_text(&mut b, r#"{"type":"follow_sandbox","follow":true}"#).await;
    loop {
        if let ServerMessage::Snapshot { show, .. } = next_msg(&mut b).await {
            assert_eq!(show.name, "sandbox");
            break;
        }
    }
    let mut seen = 0;
    for _ in 0..20 {
        seen = first_dmx_byte(&mut b).await;
        if seen == 200 {
            break;
        }
    }
    assert_eq!(seen, 200, "the follower sees the sandbox");
    // It never edits it, and what it shows is not the live: its commands
    // (a head pointed in the 3D view) reach neither. The master controls do.
    send_text(
        &mut b,
        r#"{"type":"command","id":11,"command":{"type":"set_show_name","name":"from the follower"}}"#,
    )
    .await;
    loop {
        match next_msg(&mut b).await {
            ServerMessage::Error {
                id: Some(11),
                error,
                ..
            } => {
                assert!(matches!(error, ApiError::Forbidden), "{error:?}");
                break;
            }
            ServerMessage::Ack { id: 11, .. } => panic!("the follower edited"),
            _ => {}
        }
    }
    send_text(
        &mut b,
        r#"{"type":"command","id":12,"command":{"type":"set_grand_master","level":0.6}}"#,
    )
    .await;
    loop {
        if let ServerMessage::Ack { id: 12, .. } = next_msg(&mut b).await {
            break;
        }
    }
    assert_eq!(
        fake.submitted.lock().unwrap().last(),
        Some(&Command::StopAll),
        "nothing from the follower in the sandbox"
    );
    assert_ne!(live_shared.show.load().name, "from the follower");
    send_text(&mut b, r#"{"type":"follow_sandbox","follow":false}"#).await;
    loop {
        if let ServerMessage::Snapshot { show, .. } = next_msg(&mut b).await {
            assert_eq!(show.name, "live");
            break;
        }
    }

    // Discarding gives the owner the live back in full.
    send_text(&mut a, r#"{"type":"sandbox_discard","id":3}"#).await;
    let (mut acked, mut seen) = (false, false);
    while !(acked && seen) {
        match next_msg(&mut a).await {
            ServerMessage::Ack { id: 3, .. } => acked = true,
            ServerMessage::Snapshot { show, .. } => {
                assert_eq!(show.name, "live");
                seen = true;
            }
            _ => {}
        }
    }
    drop((a, b));
    server.shutdown().await;
}

/// A client that holds a button of the console (a flash) and drops off the
/// network, or closes its page, never lets it go: the server releases the
/// buttons it pressed when the connection ends, as it does for keys.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn buttons_held_by_a_client_are_released_when_it_disconnects() {
    let engine = Engine::new(Show::new("api"), EngineConfig::default());
    let shared = engine.shared();
    // No tick loop: the commands the server sends are read here.
    let (ctx, crx) = crossbeam_channel::bounded(64);
    let (_rtx, rrx) = crossbeam_channel::bounded(64);
    let config = ApiConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        static_dir: None,
        tokens: vec![],
        local_permission: Permission::Full,
        keep_backups: 10,
        transaction_lock: Arc::new(std::sync::Mutex::new(())),
        library: Arc::new(klight_api::LiveLibrary::empty()),
        settings: Arc::default(),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
        crash_dir: None,
        log_dir: None,
        crash_count: Arc::default(),
    };
    let hooks = ApiHooks {
        status: Arc::new(SystemStatus::default),
        midi_in: None,
        key_in: None,
        learn: None,
        ports: None,
        artnet_nodes: None,
        input_profiles: None,
        user_profiles: None,
        probe: None,
        probe_end: None,
        takeovers: None,
        sandbox: None,
    };
    let server = serve(config, shared, ctx, rrx, hooks).await.unwrap();
    let url = format!("ws://{}/ws", server.local_addr);
    let (mut ws, _) = connect(&url).await;
    for (n, command) in [
        Command::WidgetPress { id: WidgetId(7) },
        Command::WidgetPress { id: WidgetId(8) },
        Command::WidgetRelease { id: WidgetId(8) },
    ]
    .into_iter()
    .enumerate()
    {
        let msg = ClientMessage::Command {
            id: n as u64 + 1,
            command,
        };
        send_text(&mut ws, &serde_json::to_string(&msg).unwrap()).await;
    }
    ws.close().await.unwrap();
    let mut seen = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        while seen.len() < 4 {
            match crx.try_recv() {
                Ok(env) => seen.push(env.command),
                Err(_) => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    })
    .await
    .expect("the held button was not released");
    // Only 7 was still held.
    assert_eq!(
        seen.last(),
        Some(&Command::WidgetRelease { id: WidgetId(7) })
    );
    assert!(crx.try_recv().is_err(), "8 was released already");
    server.shutdown().await;
}

fn held_buttons_config() -> ApiConfig {
    ApiConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        static_dir: None,
        tokens: vec![],
        local_permission: Permission::Full,
        keep_backups: 10,
        transaction_lock: Arc::new(std::sync::Mutex::new(())),
        library: Arc::new(klight_api::LiveLibrary::empty()),
        settings: Arc::default(),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
        crash_dir: None,
        log_dir: None,
        crash_count: Arc::default(),
    }
}

fn held_buttons_hooks(sandbox: Option<Arc<dyn SandboxControl>>) -> ApiHooks {
    ApiHooks {
        status: Arc::new(SystemStatus::default),
        midi_in: None,
        key_in: None,
        learn: None,
        ports: None,
        artnet_nodes: None,
        input_profiles: None,
        user_profiles: None,
        probe: None,
        probe_end: None,
        takeovers: None,
        sandbox,
    }
}

fn command_text(id: u64, command: Command) -> String {
    serde_json::to_string(&ClientMessage::Command { id, command }).unwrap()
}

/// A button is released where it was pressed. Pressed on the live, it is
/// released on the live also when its client opened a sandbox meanwhile (the
/// flash would stay on stage); pressed in a sandbox that is gone, its release
/// must not reach the live, where it would stop a function someone else runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_button_is_released_where_it_was_pressed() {
    let live = Engine::new(Show::new("live"), EngineConfig::default());
    let sandbox = Engine::new(Show::new("sandbox"), EngineConfig::default());
    // No tick loops: the commands the server sends are read here.
    let (ctx, crx) = crossbeam_channel::bounded(64);
    let (rtx, rrx) = crossbeam_channel::bounded(64);
    let fake = Arc::new(FakeSandbox {
        owner: Default::default(),
        shared: sandbox.shared(),
        results: rtx,
        submitted: Default::default(),
    });
    let hooks = held_buttons_hooks(Some(fake.clone()));
    let server = serve(held_buttons_config(), live.shared(), ctx, rrx, hooks)
        .await
        .unwrap();
    let url = format!("ws://{}/ws", server.local_addr);
    let (mut a, _) = connect(&url).await;
    let ack = |want: u64| move |m: &ServerMessage| matches!(m, ServerMessage::Ack { id, .. } if *id == want);
    async fn wait<S>(ws: &mut S, done: impl Fn(&ServerMessage) -> bool)
    where
        S: StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
    {
        while !done(&next_msg(ws).await) {}
    }

    // Pressed on the live, then a sandbox is opened, then released.
    send_text(
        &mut a,
        &command_text(1, Command::WidgetPress { id: WidgetId(7) }),
    )
    .await;
    send_text(&mut a, r#"{"type":"sandbox_enter","id":5}"#).await;
    wait(&mut a, ack(5)).await;
    send_text(
        &mut a,
        &command_text(2, Command::WidgetRelease { id: WidgetId(7) }),
    )
    .await;
    // Pressed in the sandbox, then the sandbox is discarded, then the client leaves.
    send_text(
        &mut a,
        &command_text(3, Command::WidgetPress { id: WidgetId(8) }),
    )
    .await;
    wait(&mut a, ack(3)).await;
    send_text(&mut a, r#"{"type":"sandbox_discard","id":6}"#).await;
    wait(&mut a, ack(6)).await;
    a.close().await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;

    let on_live: Vec<Command> = crx.try_iter().map(|env| env.command).collect();
    assert_eq!(
        on_live,
        [
            Command::WidgetPress { id: WidgetId(7) },
            Command::WidgetRelease { id: WidgetId(7) },
        ]
    );
    assert_eq!(
        *fake.submitted.lock().unwrap(),
        [Command::WidgetPress { id: WidgetId(8) }]
    );
    server.shutdown().await;
}

/// A release the engine could not take (its queue was full) leaves the
/// button held: the server still releases it when its client leaves.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_release_the_engine_refused_is_sent_again_when_the_client_leaves() {
    let engine = Engine::new(Show::new("api"), EngineConfig::default());
    // Room for one command, and nobody reads it yet.
    let (ctx, crx) = crossbeam_channel::bounded(1);
    let (_rtx, rrx) = crossbeam_channel::bounded(64);
    let server = serve(
        held_buttons_config(),
        engine.shared(),
        ctx,
        rrx,
        held_buttons_hooks(None),
    )
    .await
    .unwrap();
    let url = format!("ws://{}/ws", server.local_addr);
    let (mut ws, _) = connect(&url).await;
    send_text(
        &mut ws,
        &command_text(1, Command::WidgetPress { id: WidgetId(7) }),
    )
    .await;
    send_text(
        &mut ws,
        &command_text(2, Command::WidgetRelease { id: WidgetId(7) }),
    )
    .await;
    loop {
        if let ServerMessage::Error {
            id: Some(2), error, ..
        } = next_msg(&mut ws).await
        {
            assert!(matches!(error, ApiError::Busy), "{error:?}");
            break;
        }
    }
    // The press reached the engine, the release did not.
    assert_eq!(
        crx.try_recv().unwrap().command,
        Command::WidgetPress { id: WidgetId(7) }
    );
    ws.close().await.unwrap();
    let released = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match crx.try_recv() {
                Ok(env) => return env.command,
                Err(_) => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    })
    .await
    .expect("the button the engine never saw released stays on");
    assert_eq!(released, Command::WidgetRelease { id: WidgetId(7) });
    server.shutdown().await;
}
