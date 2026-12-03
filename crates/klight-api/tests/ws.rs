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
        library: Arc::new(vec![]),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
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
        library: Arc::new(vec![]),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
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
        library: Arc::new(vec![]),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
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
        library: Arc::new(vec![]),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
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
        library: Arc::new(vec![]),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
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
        library: Arc::new(vec![]),
        show_path: Arc::new(RwLock::new(std::path::PathBuf::from("show.json"))),
        startup_show_path: std::path::PathBuf::from("show.json"),
        show_recovery: Arc::new(RwLock::new(None)),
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
