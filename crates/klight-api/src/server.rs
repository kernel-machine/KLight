//! WebSocket server. Talks to the engine only through the command queue and
//! the published snapshots, so it can never block the tick loop.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, State};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use crossbeam_channel::{Receiver, Sender, TrySendError};
use futures_util::{SinkExt, StreamExt};
use klight_engine_core::EngineShared;
use klight_model::{ClientId, Command, CommandEnvelope, CommandResult, CommandSource, UniverseId};
use tokio::sync::{mpsc, oneshot};

use crate::protocol::*;

#[derive(Debug, Clone)]
pub struct TokenGrant {
    pub token: String,
    pub permission: Permission,
}

#[derive(Debug, Clone)]
pub struct ApiConfig {
    pub bind: SocketAddr,
    /// Directory with the built web UI, served to remote clients.
    pub static_dir: Option<PathBuf>,
    pub tokens: Vec<TokenGrant>,
    /// Permission for loopback clients (the local desktop UI).
    pub local_permission: Permission,
    /// Fixture definitions available for patching.
    pub library: Arc<Library>,
}

pub type StatusFn = Arc<dyn Fn() -> SystemStatus + Send + Sync>;
pub type MidiInFn = Arc<dyn Fn(ClientId, &str, &[u8]) + Send + Sync>;
pub type KeyInFn = Arc<dyn Fn(ClientId, &str, [bool; 3], bool) + Send + Sync>;
pub type LearnFn = Arc<dyn Fn(ClientId) + Send + Sync>;
pub type PortsFn = Arc<dyn Fn() -> Vec<SerialPortInfo> + Send + Sync>;
pub type ArtNetNodesFn = Arc<dyn Fn() -> Vec<ArtNetNodeInfo> + Send + Sync>;
pub type TakeoversFn = Arc<dyn Fn() -> Vec<TakeoverInfo> + Send + Sync>;
pub type InputProfilesFn = Arc<dyn Fn() -> Vec<InputProfileInfo> + Send + Sync>;

/// What the API needs of the sandbox (SPEC §8.5), implemented by the host.
/// The server only routes: the rules are the core's.
pub trait SandboxControl: Send + Sync {
    /// The open sandbox, as clients see it (`orphaned` is worked out by the
    /// server, which knows who is connected).
    fn status(&self) -> SandboxStatus;
    /// The client working in the open sandbox and what the sandbox engine
    /// publishes: that client sees it in place of the live.
    fn owner_view(&self) -> Option<(ClientId, Arc<EngineShared>)>;
    /// Opens the sandbox for `client`. `remote` clients need the PIN of the
    /// show, if it has one.
    fn enter(&self, client: ClientId, remote: bool, pin: Option<&str>) -> Result<(), ApiError>;
    /// A command of the owner, for the sandbox engine; its result comes back
    /// on the results channel.
    fn submit(&self, env: CommandEnvelope) -> Result<(), ApiError>;
    /// The command that hands the sandbox over to the live, to be queued
    /// there with `id`; its result comes back to [`Self::result`].
    fn commit(&self, client: ClientId, id: u64) -> Result<CommandEnvelope, ApiError>;
    /// The commit could not be queued on the live: the sandbox is usable
    /// again instead of waiting for an answer that will never come.
    fn abort_commit(&self, client: ClientId);
    /// Closes the sandbox without a commit. Only its owner, or anyone with
    /// full permission when the owner went away.
    fn discard(&self, client: ClientId, orphaned: bool) -> Result<(), ApiError>;
    /// Gives the sandbox to `client`, if its owner went away.
    fn take_over(&self, client: ClientId, orphaned: bool) -> Result<(), ApiError>;
    fn restore(&self, client: ClientId) -> Result<(), ApiError>;
    fn dismiss_restore(&self);
    /// Every command result passes here, for the commit.
    fn result(&self, result: &CommandResult);
    /// MIDI learn for the owner: the control caught is held back from the live.
    fn learn(&self, client: ClientId);
    fn learn_end(&self);
    /// A client disconnected.
    fn client_gone(&self, client: ClientId);
}

#[derive(Clone)]
pub struct ApiHooks {
    pub status: StatusFn,
    pub midi_in: Option<MidiInFn>,
    pub key_in: Option<KeyInFn>,
    pub learn: Option<LearnFn>,
    pub ports: Option<PortsFn>,
    /// Art-Net nodes seen on the network lately.
    pub artnet_nodes: Option<ArtNetNodesFn>,
    pub input_profiles: Option<InputProfilesFn>,
    /// Faders still travelling to the value of their widget (soft takeover).
    pub takeovers: Option<TakeoversFn>,
    /// The sandbox (SPEC §8.5); `None` in engines built without one.
    pub sandbox: Option<Arc<dyn SandboxControl>>,
}

const CLIENT_QUEUE: usize = 1024;
/// Keys one client may hold at once; a press beyond is ignored.
const MAX_HELD_KEYS: usize = 32;

/// The DMX frames one connection asked for, and how often (outside the tick
/// loop: it only decides what the API thread sends).
#[derive(Default)]
struct DmxSubscription {
    universes: Vec<UniverseId>,
    /// Shortest time between two sends; zero is no limit.
    min_interval: Duration,
    last_sent: Option<Instant>,
    /// Shows the stage even to the owner of a sandbox.
    live: bool,
}

/// The slowest rate a client can ask for; below it the rate is this one.
const MIN_DMX_RATE_HZ: f32 = 0.5;

impl DmxSubscription {
    fn set(&mut self, universes: Vec<UniverseId>, max_rate_hz: Option<f32>, live: bool) {
        self.live = live;
        self.universes = universes.into_iter().take(64).collect();
        self.min_interval = match max_rate_hz {
            Some(hz) if hz.is_finite() && hz > 0.0 => {
                Duration::from_secs_f64(1.0 / f64::from(hz.max(MIN_DMX_RATE_HZ)))
            }
            _ => Duration::ZERO,
        };
        self.last_sent = None;
    }

    /// The universes to send now, if the time since the last send allows it.
    /// What is sent is read at that moment, so the latest frame always wins
    /// and frames in between are skipped.
    fn due(&mut self, now: Instant) -> Vec<UniverseId> {
        if self.universes.is_empty() {
            return Vec::new();
        }
        if let Some(last) = self.last_sent {
            if now.saturating_duration_since(last) < self.min_interval {
                return Vec::new();
            }
        }
        self.last_sent = Some(now);
        self.universes.clone()
    }
}

struct ClientHandle {
    tx: mpsc::Sender<ServerMessage>,
    seq: AtomicU64,
    dropped: AtomicU64,
    dmx: Mutex<DmxSubscription>,
}

#[derive(Default)]
struct Hub {
    clients: Mutex<BTreeMap<ClientId, Arc<ClientHandle>>>,
    pending: Mutex<HashMap<u64, (ClientId, u64)>>,
    next_cmd: AtomicU64,
    next_client: AtomicU32,
}

impl Hub {
    fn client(&self, id: ClientId) -> Option<Arc<ClientHandle>> {
        self.clients.lock().ok().and_then(|c| c.get(&id).cloned())
    }

    fn all(&self) -> Vec<(ClientId, Arc<ClientHandle>)> {
        self.clients
            .lock()
            .map(|c| c.iter().map(|(k, v)| (*k, v.clone())).collect())
            .unwrap_or_default()
    }

    fn count(&self) -> u32 {
        self.clients
            .lock()
            .map(|c| u32::try_from(c.len()).unwrap_or(u32::MAX))
            .unwrap_or(0)
    }

    /// Never blocks: a full client queue drops the message (the gap in
    /// `seq` tells the client to resync).
    fn send(&self, handle: &ClientHandle, mut msg: ServerMessage) {
        let seq = handle.seq.fetch_add(1, Ordering::Relaxed) + 1;
        msg.set_seq(seq);
        if let Err(mpsc::error::TrySendError::Full(_)) = handle.tx.try_send(msg) {
            handle.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[derive(Clone)]
struct AppState {
    hub: Arc<Hub>,
    shared: Arc<EngineShared>,
    commands: Sender<CommandEnvelope>,
    config: Arc<ApiConfig>,
    hooks: ApiHooks,
}

pub struct ApiServer {
    pub local_addr: SocketAddr,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<()>>,
    hub: Arc<Hub>,
}

impl ApiServer {
    pub fn client_count(&self) -> u32 {
        self.hub.count()
    }

    /// Sends controller feedback to a remote MIDI bridge client.
    pub fn send_midi(&self, client: ClientId, device: &str, bytes: Vec<u8>) {
        if let Some(h) = self.hub.client(client) {
            self.hub.send(
                &h,
                ServerMessage::MidiOut {
                    seq: 0,
                    device: device.to_owned(),
                    bytes,
                },
            );
        }
    }

    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(t) = self.task.take() {
            let _ = t.await;
        }
    }
}

/// Handle usable from any thread to reach connected clients.
#[derive(Clone)]
pub struct ClientLink(Arc<Hub>);

impl ClientLink {
    pub fn count(&self) -> u32 {
        self.0.count()
    }

    /// Sends a message to one client (never blocks; dropped if the client is slow).
    pub fn send(&self, client: ClientId, msg: ServerMessage) {
        if let Some(h) = self.0.client(client) {
            self.0.send(&h, msg);
        }
    }
}

impl ApiServer {
    pub fn link(&self) -> ClientLink {
        ClientLink(self.hub.clone())
    }
}

/// Starts the server. Must be called inside a Tokio runtime.
pub async fn serve(
    config: ApiConfig,
    shared: Arc<EngineShared>,
    commands: Sender<CommandEnvelope>,
    results: Receiver<CommandResult>,
    hooks: ApiHooks,
) -> std::io::Result<ApiServer> {
    let hub = Arc::new(Hub::default());
    let state = AppState {
        hub: hub.clone(),
        shared: shared.clone(),
        commands,
        config: Arc::new(config.clone()),
        hooks,
    };

    // Command results → clients (blocking receiver on its own thread).
    {
        let hub = hub.clone();
        let sandbox_hook = state.hooks.sandbox.clone();
        std::thread::Builder::new()
            .name("klight-api-results".into())
            .spawn(move || {
                while let Ok(r) = results.recv() {
                    if let Some(sb) = &sandbox_hook {
                        sb.result(&r);
                    }
                    let target = hub.pending.lock().ok().and_then(|mut p| p.remove(&r.id));
                    let Some((client, id)) = target else { continue };
                    let Some(h) = hub.client(client) else {
                        continue;
                    };
                    let msg = match r.result {
                        Ok(o) => ServerMessage::Ack {
                            seq: 0,
                            id,
                            warnings: o.warnings,
                            show_seq: o.show_seq,
                        },
                        Err(error) => ServerMessage::Error {
                            seq: 0,
                            id: Some(id),
                            error: ApiError::Command { error },
                        },
                    };
                    hub.send(&h, msg);
                }
            })?;
    }

    tokio::spawn(broadcast_loop(state.clone()));

    let mut app = Router::new()
        .route("/ws", get(ws_handler))
        .route("/api/health", get(health))
        .route("/api/library", get(library))
        .route("/api/library/definition", get(library_definition))
        .route("/api/runtime", get(runtime_state))
        .route("/api/ports", get(ports))
        .route("/api/artnet/nodes", get(artnet_nodes))
        .route("/api/input-profiles", get(input_profiles));
    if let Some(dir) = &config.static_dir {
        let index = dir.join("index.html");
        app = app.fallback_service(
            tower_http::services::ServeDir::new(dir)
                .fallback(tower_http::services::ServeFile::new(index)),
        );
    }
    // Static files (UI, WebAssembly module, JSON) are compressed for remote clients.
    let app = app
        .with_state(state)
        .layer(tower_http::compression::CompressionLayer::new());

    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    let local_addr = listener.local_addr()?;
    let (tx, rx) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        let server = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async {
            let _ = rx.await;
        });
        if let Err(e) = server.await {
            tracing::error!("API server error: {e}");
        }
    });
    tracing::info!("API listening on {local_addr}");
    Ok(ApiServer {
        local_addr,
        shutdown: Some(tx),
        task: Some(task),
        hub,
    })
}

async fn health(State(s): State<AppState>) -> impl IntoResponse {
    let stats = s.shared.stats.snapshot();
    Json(serde_json::json!({ "ok": true, "ticks": stats.ticks, "clients": s.hub.count() }))
}

async fn ports(State(s): State<AppState>) -> impl IntoResponse {
    // Enumeration may touch the OS: keep it off the async workers.
    let f = s.hooks.ports.clone();
    let list = tokio::task::spawn_blocking(move || f.map(|f| f()).unwrap_or_default())
        .await
        .unwrap_or_default();
    Json(list)
}

async fn artnet_nodes(State(s): State<AppState>) -> impl IntoResponse {
    // Starting the scanner binds a socket and spawns a thread, behind a
    // mutex: keep it off the async workers.
    let f = s.hooks.artnet_nodes.clone();
    let list: Vec<ArtNetNodeInfo> =
        tokio::task::spawn_blocking(move || f.map(|f| f()).unwrap_or_default())
            .await
            .unwrap_or_else(|e| {
                tracing::error!("Art-Net node list failed: {e}");
                Vec::new()
            });
    Json(list)
}

async fn input_profiles(State(s): State<AppState>) -> impl IntoResponse {
    let list: Vec<InputProfileInfo> = s
        .hooks
        .input_profiles
        .as_ref()
        .map(|f| f())
        .unwrap_or_default();
    Json(list)
}

async fn runtime_state(State(s): State<AppState>) -> impl IntoResponse {
    Json(s.shared.snapshot.load().as_ref().clone())
}

async fn library(State(s): State<AppState>) -> impl IntoResponse {
    let entries: Vec<LibraryEntry> = s.config.library.iter().map(LibraryEntry::of).collect();
    Json(entries)
}

async fn library_definition(
    State(s): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<HashMap<String, String>>,
) -> axum::response::Response {
    let key = q.get("key").map(String::as_str).unwrap_or("");
    match s.config.library.iter().find(|d| d.key().0 == key) {
        Some(d) => Json(d.clone()).into_response(),
        None => (
            axum::http::StatusCode::NOT_FOUND,
            "unknown fixture definition",
        )
            .into_response(),
    }
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
) -> impl IntoResponse {
    ws.max_message_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| connection(socket, addr, s))
}

/// What the engine publishes for `client`: the sandbox it works in, if it has
/// one open (SPEC §8.5), otherwise the live.
fn view_of(s: &AppState, client: ClientId) -> Arc<EngineShared> {
    s.hooks
        .sandbox
        .as_ref()
        .and_then(|c| c.owner_view())
        .filter(|(owner, _)| *owner == client)
        .map_or_else(|| s.shared.clone(), |(_, shared)| shared)
}

fn full_snapshot(s: &AppState, client: ClientId) -> ServerMessage {
    let shared = view_of(s, client);
    ServerMessage::Snapshot {
        seq: 0,
        show_seq: shared.show_seq.load(Ordering::Relaxed),
        show: Box::new(shared.show.load().as_ref().clone()),
        runtime: Box::new(shared.snapshot.load().as_ref().clone()),
        status: status_with_clients(s),
    }
}

fn current_takeovers(s: &AppState) -> Vec<TakeoverInfo> {
    s.hooks.takeovers.as_ref().map(|f| f()).unwrap_or_default()
}

fn status_with_clients(s: &AppState) -> SystemStatus {
    let mut st = (s.hooks.status)();
    st.clients = s.hub.count();
    st.takeovers = current_takeovers(s);
    if let Some(sb) = &s.hooks.sandbox {
        st.sandbox = sb.status();
        st.sandbox.orphaned = st.sandbox.owner.is_some_and(|o| s.hub.client(o).is_none());
    }
    st
}

async fn send_direct(socket: &mut WebSocket, msg: &ServerMessage) -> bool {
    match serde_json::to_string(msg) {
        Ok(text) => socket.send(Message::Text(text.into())).await.is_ok(),
        Err(_) => false,
    }
}

async fn connection(mut socket: WebSocket, addr: SocketAddr, s: AppState) {
    let local = addr.ip().is_loopback();

    // Handshake: first message must be `hello`.
    let hello = tokio::time::timeout(Duration::from_secs(10), socket.next()).await;
    let token = match hello {
        Ok(Some(Ok(Message::Text(t)))) => match parse_client_message(t.as_str()) {
            Ok(ClientMessage::Hello { token, .. }) => token,
            _ => {
                let _ = send_direct(
                    &mut socket,
                    &ServerMessage::Error {
                        seq: 0,
                        id: None,
                        error: ApiError::Malformed {
                            reason: "expected hello".into(),
                        },
                    },
                )
                .await;
                return;
            }
        },
        _ => return,
    };
    let permission = if local {
        Some(s.config.local_permission)
    } else {
        token.and_then(|t| {
            s.config
                .tokens
                .iter()
                .find(|g| g.token == t)
                .map(|g| g.permission)
        })
    };
    let Some(permission) = permission else {
        let _ = send_direct(
            &mut socket,
            &ServerMessage::Error {
                seq: 0,
                id: None,
                error: ApiError::Unauthorized,
            },
        )
        .await;
        return;
    };

    let id = ClientId(s.hub.next_client.fetch_add(1, Ordering::Relaxed) + 1);
    let (tx, mut rx) = mpsc::channel::<ServerMessage>(CLIENT_QUEUE);
    let handle = Arc::new(ClientHandle {
        tx,
        seq: AtomicU64::new(0),
        dropped: AtomicU64::new(0),
        dmx: Mutex::new(DmxSubscription::default()),
    });
    if let Ok(mut c) = s.hub.clients.lock() {
        c.insert(id, handle.clone());
    }
    tracing::info!(client = id.0, %addr, ?permission, "client connected");

    let welcome = ServerMessage::Welcome {
        client: id,
        permission,
        protocol: PROTOCOL_VERSION,
        server: format!("klight-engine {}", env!("CARGO_PKG_VERSION")),
    };
    if !send_direct(&mut socket, &welcome).await {
        unregister(&s, id);
        return;
    }
    s.hub.send(&handle, full_snapshot(&s, id));

    let (mut sink, mut stream) = socket.split();
    let writer = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            let Ok(text) = serde_json::to_string(&msg) else {
                continue;
            };
            if sink.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });

    let source = if local {
        CommandSource::LocalUi
    } else {
        CommandSource::Remote { client: id }
    };
    // Keys this client holds, each with the modifiers it went down with
    // (`G` and `Shift+G` are two keys): let go when it leaves, since it can
    // no longer say so itself.
    let mut held_keys: BTreeSet<(String, [bool; 3])> = BTreeSet::new();
    while let Some(Ok(msg)) = stream.next().await {
        let text = match msg {
            Message::Text(t) => t,
            Message::Close(_) => break,
            _ => continue,
        };
        match parse_client_message(text.as_str()) {
            Err(error) => s.hub.send(
                &handle,
                ServerMessage::Error {
                    seq: 0,
                    id: None,
                    error,
                },
            ),
            Ok(ClientMessage::Hello { .. }) => {}
            Ok(ClientMessage::Command {
                id: cmd_id,
                command,
            }) => {
                if !permission.allows(&command) {
                    s.hub.send(
                        &handle,
                        ServerMessage::Error {
                            seq: 0,
                            id: Some(cmd_id),
                            error: ApiError::Forbidden,
                        },
                    );
                    continue;
                }
                let global = s.hub.next_cmd.fetch_add(1, Ordering::Relaxed) + 1;
                if let Ok(mut p) = s.hub.pending.lock() {
                    p.insert(global, (id, cmd_id));
                }
                let env = CommandEnvelope {
                    id: global,
                    source: source.clone(),
                    command,
                };
                // The owner of a sandbox works in it (SPEC §8.5), except for
                // the master controls, which always reach the live (§13).
                let master = is_master_command(&env.command);
                let sandbox = s
                    .hooks
                    .sandbox
                    .as_ref()
                    .filter(|c| !master && c.owner_view().is_some_and(|(o, _)| o == id));
                let sent = match sandbox {
                    Some(c) => c.submit(env),
                    None => match s.commands.try_send(env) {
                        Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                            Err(ApiError::Busy)
                        }
                        Ok(()) => Ok(()),
                    },
                };
                if let Err(error) = sent {
                    if let Ok(mut p) = s.hub.pending.lock() {
                        p.remove(&global);
                    }
                    s.hub.send(
                        &handle,
                        ServerMessage::Error {
                            seq: 0,
                            id: Some(cmd_id),
                            error,
                        },
                    );
                }
            }
            Ok(ClientMessage::RequestSnapshot) => s.hub.send(&handle, full_snapshot(&s, id)),
            Ok(ClientMessage::SubscribeDmx {
                universes,
                max_rate_hz,
                live,
            }) => {
                if let Ok(mut d) = handle.dmx.lock() {
                    d.set(universes, max_rate_hz, live);
                }
            }
            Ok(ClientMessage::MidiIn { device, bytes }) => {
                if permission == Permission::ReadOnly {
                    continue;
                }
                if let Some(f) = &s.hooks.midi_in {
                    f(id, &device, &bytes);
                }
            }
            Ok(ClientMessage::KeyIn {
                code,
                ctrl,
                shift,
                alt,
                down,
            }) => {
                if permission == Permission::ReadOnly {
                    continue;
                }
                // A key that can never be bound (not a key, or one the browser
                // keeps) has nothing to press: it is neither forwarded nor
                // kept, so a client cannot fill the map with made-up codes.
                if klight_model::input_map::key_refusal(&code, ctrl, alt).is_some() {
                    continue;
                }
                let mods = [ctrl, shift, alt];
                let key = (code, mods);
                if down {
                    // More keys than hands: the press is ignored.
                    if held_keys.len() >= MAX_HELD_KEYS && !held_keys.contains(&key) {
                        continue;
                    }
                    held_keys.insert(key.clone());
                } else {
                    held_keys.remove(&key);
                }
                let (code, _) = key;
                if let Some(f) = &s.hooks.key_in {
                    f(id, &code, mods, down);
                }
            }
            Ok(ClientMessage::MidiLearn) => {
                if permission != Permission::Full {
                    s.hub.send(
                        &handle,
                        ServerMessage::Error {
                            seq: 0,
                            id: None,
                            error: ApiError::Forbidden,
                        },
                    );
                } else if let Some(c) = s
                    .hooks
                    .sandbox
                    .as_ref()
                    .filter(|c| c.owner_view().is_some_and(|(o, _)| o == id))
                {
                    // Controllers stay on the live: the control learned is
                    // held back from it until the learn ends (SPEC §8.5).
                    c.learn(id);
                } else if let Some(f) = &s.hooks.learn {
                    f(id);
                }
            }
            Ok(ClientMessage::MidiLearnEnd) => {
                // Only the owner's learn holds a control back.
                if let Some(c) = s
                    .hooks
                    .sandbox
                    .as_ref()
                    .filter(|c| c.owner_view().is_some_and(|(o, _)| o == id))
                {
                    c.learn_end();
                }
            }
            Ok(ClientMessage::SandboxEnter { pin, id: req }) => {
                let r = match (&s.hooks.sandbox, permission) {
                    (_, p) if p != Permission::Full => Err(ApiError::Forbidden),
                    (Some(c), _) => {
                        let c = c.clone();
                        let remote = !local;
                        blocking_sandbox(move || c.enter(id, remote, pin.as_deref())).await
                    }
                    (None, _) => Err(sandbox_error("this engine has no sandbox")),
                };
                sandbox_reply(&s, &handle, req, r);
            }
            Ok(ClientMessage::SandboxCommit { id: cmd_id }) => {
                let global = s.hub.next_cmd.fetch_add(1, Ordering::Relaxed) + 1;
                let r = match (&s.hooks.sandbox, permission) {
                    (_, p) if p != Permission::Full => Err(ApiError::Forbidden),
                    (Some(c), _) => {
                        let c = c.clone();
                        blocking_sandbox(move || c.commit(id, global)).await
                    }
                    (None, _) => Err(sandbox_error("this engine has no sandbox")),
                };
                match r {
                    Ok(env) => {
                        if let Ok(mut p) = s.hub.pending.lock() {
                            p.insert(global, (id, cmd_id));
                        }
                        if s.commands.try_send(env).is_err() {
                            if let Ok(mut p) = s.hub.pending.lock() {
                                p.remove(&global);
                            }
                            // Nothing will answer: the sandbox is not "on its
                            // way" to the live any more.
                            if let Some(c) = &s.hooks.sandbox {
                                c.abort_commit(id);
                            }
                            sandbox_reply(&s, &handle, Some(cmd_id), Err(ApiError::Busy));
                        }
                    }
                    Err(e) => sandbox_reply(&s, &handle, Some(cmd_id), Err(e)),
                }
            }
            Ok(ClientMessage::SandboxDiscard { id: req }) => {
                let r = match (&s.hooks.sandbox, permission) {
                    (_, p) if p != Permission::Full => Err(ApiError::Forbidden),
                    (Some(c), _) => {
                        let orphaned = c
                            .owner_view()
                            .is_none_or(|(o, _)| s.hub.client(o).is_none());
                        let c = c.clone();
                        blocking_sandbox(move || c.discard(id, orphaned)).await
                    }
                    (None, _) => Err(sandbox_error("this engine has no sandbox")),
                };
                sandbox_reply(&s, &handle, req, r);
            }
            Ok(ClientMessage::SandboxTakeOver { id: req }) => {
                let r = match (&s.hooks.sandbox, permission) {
                    (_, p) if p != Permission::Full => Err(ApiError::Forbidden),
                    (Some(c), _) => {
                        let orphaned = c
                            .owner_view()
                            .is_none_or(|(o, _)| s.hub.client(o).is_none());
                        c.take_over(id, orphaned)
                    }
                    (None, _) => Err(sandbox_error("this engine has no sandbox")),
                };
                sandbox_reply(&s, &handle, req, r);
            }
            Ok(ClientMessage::SandboxRestore { id: req }) => {
                let r = match (&s.hooks.sandbox, permission) {
                    (_, p) if p != Permission::Full => Err(ApiError::Forbidden),
                    (Some(c), _) => {
                        let c = c.clone();
                        blocking_sandbox(move || c.restore(id)).await
                    }
                    (None, _) => Err(sandbox_error("this engine has no sandbox")),
                };
                sandbox_reply(&s, &handle, req, r);
            }
            Ok(ClientMessage::SandboxDismissRestore) => {
                if permission == Permission::Full {
                    if let Some(c) = &s.hooks.sandbox {
                        c.dismiss_restore();
                    }
                }
            }
            Ok(ClientMessage::Ping) => s.hub.send(&handle, ServerMessage::Pong { seq: 0 }),
        }
    }
    if let Some(f) = &s.hooks.key_in {
        for (code, mods) in &held_keys {
            f(id, code, *mods, false);
        }
    }
    unregister(&s, id);
    writer.abort();
    tracing::info!(client = id.0, "client disconnected");
}

/// The controls an operator must always reach on the live, also while working
/// in a sandbox (SPEC §8.5, §13): blackout, grand master, stop all and tempo.
fn is_master_command(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::SetBlackout { .. }
            | Command::ToggleBlackout
            | Command::SetGrandMaster { .. }
            | Command::StopAll
            | Command::TapTempo
            | Command::SetBpm { .. }
            | Command::SetTempoSource { .. }
            | Command::ResumeSync
    )
}

/// Runs a sandbox call that may wait (for the live, for a thread to stop)
/// off the async workers.
async fn blocking_sandbox<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f)
        .await
        .unwrap_or_else(|_| Err(sandbox_error("the sandbox call failed")))
}

fn sandbox_error(reason: &str) -> ApiError {
    ApiError::Sandbox {
        reason: reason.into(),
    }
}

/// The answer to a sandbox request: an `ack` (when the client asked for one
/// with an id) or an `error`. What changed is seen in the status.
fn sandbox_reply(s: &AppState, h: &ClientHandle, id: Option<u64>, r: Result<(), ApiError>) {
    match (r, id) {
        (Ok(()), Some(id)) => s.hub.send(
            h,
            ServerMessage::Ack {
                seq: 0,
                id,
                warnings: Vec::new(),
                show_seq: 0,
            },
        ),
        (Ok(()), None) => {}
        (Err(error), id) => s.hub.send(h, ServerMessage::Error { seq: 0, id, error }),
    }
}

fn unregister(s: &AppState, id: ClientId) {
    if let Some(c) = &s.hooks.sandbox {
        c.client_gone(id);
    }
    if let Ok(mut c) = s.hub.clients.lock() {
        c.remove(&id);
    }
    if let Ok(mut p) = s.hub.pending.lock() {
        p.retain(|_, (c, _)| *c != id);
    }
}

/// What one engine (the live, or the sandbox of its owner) has published to
/// the clients that see it, so that only changes are sent.
struct Feed {
    show_seq: u64,
    rt_seq: u64,
    levels: Vec<FaderLevel>,
}

impl Feed {
    fn of(shared: &EngineShared) -> Self {
        Self {
            show_seq: shared.show_seq.load(Ordering::Relaxed),
            rt_seq: shared.snapshot.load().seq,
            levels: Vec::new(),
        }
    }

    /// Sends the show and the runtime state to `clients` when they changed.
    fn send_changes(&mut self, hub: &Hub, shared: &EngineShared, clients: &[Arc<ClientHandle>]) {
        let ss = shared.show_seq.load(Ordering::Relaxed);
        if ss != self.show_seq {
            self.show_seq = ss;
            let show = shared.show.load_full();
            for h in clients {
                hub.send(
                    h,
                    ServerMessage::ShowChanged {
                        seq: 0,
                        show_seq: ss,
                        show: Box::new(show.as_ref().clone()),
                    },
                );
            }
        }
        let snap = shared.snapshot.load_full();
        if snap.seq != self.rt_seq {
            self.rt_seq = snap.seq;
            for h in clients {
                hub.send(
                    h,
                    ServerMessage::Runtime {
                        seq: 0,
                        runtime: snap.as_ref().clone(),
                    },
                );
            }
        }
    }

    /// Sends the levels below the channel faders when they changed, and every
    /// half second (`refresh`) for the clients that just connected.
    fn send_levels(
        &mut self,
        hub: &Hub,
        shared: &EngineShared,
        clients: &[Arc<ClientHandle>],
        refresh: bool,
    ) {
        let levels: Vec<FaderLevel> = shared
            .fader_levels()
            .into_iter()
            .map(|(widget, level)| FaderLevel { widget, level })
            .collect();
        let changed = levels != self.levels;
        if changed || (refresh && !levels.is_empty()) {
            for h in clients {
                hub.send(
                    h,
                    ServerMessage::FaderLevels {
                        seq: 0,
                        levels: levels.clone(),
                    },
                );
            }
            self.levels = levels;
        }
    }
}

async fn broadcast_loop(s: AppState) {
    let mut live = Feed::of(&s.shared);
    let mut sandbox: Option<Feed> = None;
    // Who sees a sandbox, and which one: a change is a new view.
    let mut view: Option<(ClientId, usize)> = None;
    let mut tick: u64 = 0;
    let mut last_takeovers = Vec::new();
    let mut last_inputs: Vec<u64> = Vec::new();
    let mut last_status_sandbox = SandboxStatus::default();
    let mut interval = tokio::time::interval(Duration::from_millis(25));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        tick += 1;
        let clients = s.hub.all();
        let owner = s.hooks.sandbox.as_ref().and_then(|c| c.owner_view());
        // Whoever enters, leaves or gets a restarted sandbox sees the other
        // state in full at once (SPEC §8.5).
        let now_view = owner
            .as_ref()
            .map(|(c, shared)| (*c, Arc::as_ptr(shared) as usize));
        if now_view != view {
            for c in [view.map(|v| v.0), now_view.map(|v| v.0)]
                .into_iter()
                .flatten()
            {
                if let Some(h) = s.hub.client(c) {
                    s.hub.send(&h, full_snapshot(&s, c));
                }
            }
            sandbox = owner.as_ref().map(|(_, shared)| Feed::of(shared));
            view = now_view;
        }
        let owner_id = owner.as_ref().map(|(c, _)| *c);
        let others: Vec<Arc<ClientHandle>> = clients
            .iter()
            .filter(|(c, _)| Some(*c) != owner_id)
            .map(|(_, h)| h.clone())
            .collect();
        live.send_changes(&s.hub, &s.shared, &others);
        if let (Some((c, shared)), Some(feed)) = (&owner, sandbox.as_mut()) {
            if let Some(h) = s.hub.client(*c) {
                feed.send_changes(&s.hub, shared, std::slice::from_ref(&h));
            }
        }
        // A control travelling to its fader is drawn live: send the status as
        // soon as the positions change, not only every half second.
        let takeovers = current_takeovers(&s);
        let moved = takeovers != last_takeovers;
        last_takeovers = takeovers;
        if !clients.is_empty() {
            // The control just moved on a controller is shown live: send the
            // status as soon as a message arrives.
            let status = status_with_clients(&s);
            let inputs: Vec<u64> = status.inputs.iter().map(|i| i.events).collect();
            let heard = inputs != last_inputs;
            last_inputs = inputs;
            // The sandbox opening, closing or counting an edit shows at once.
            let sandbox_changed = status.sandbox != last_status_sandbox;
            last_status_sandbox = status.sandbox.clone();
            if tick.is_multiple_of(20) || moved || heard || sandbox_changed {
                for (_, h) in &clients {
                    s.hub.send(
                        h,
                        ServerMessage::Status {
                            seq: 0,
                            status: status.clone(),
                        },
                    );
                }
            }
        }
        if tick.is_multiple_of(2) {
            let refresh = tick.is_multiple_of(20);
            live.send_levels(&s.hub, &s.shared, &others, refresh);
            if let (Some((c, shared)), Some(feed)) = (&owner, sandbox.as_mut()) {
                if let Some(h) = s.hub.client(*c) {
                    feed.send_levels(&s.hub, shared, std::slice::from_ref(&h), refresh);
                }
            }
            let mut frame = [0u8; 512];
            for (client, h) in &clients {
                let (subs, wants_live) = h
                    .dmx
                    .lock()
                    .map(|mut d| (d.due(Instant::now()), d.live))
                    .unwrap_or_default();
                // The owner of a sandbox sees it, unless it asked for the
                // stage (SPEC §8.5).
                let shared = match &owner {
                    Some((c, sandbox)) if c == client && !wants_live => sandbox,
                    _ => &s.shared,
                };
                for u in subs {
                    if let Some(slot) = shared.output(u) {
                        slot.read(&mut frame);
                        s.hub.send(
                            h,
                            ServerMessage::Dmx {
                                seq: 0,
                                universe: u,
                                data: frame.to_vec(),
                            },
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod dmx_rate_tests {
    use super::*;

    fn sub(rate: Option<f32>) -> DmxSubscription {
        let mut s = DmxSubscription::default();
        s.set(vec![UniverseId(1), UniverseId(2)], rate, false);
        s
    }

    #[test]
    fn without_a_rate_every_call_sends() {
        let mut s = sub(None);
        let t = Instant::now();
        assert_eq!(s.due(t).len(), 2);
        assert_eq!(s.due(t).len(), 2);
    }

    #[test]
    fn a_rate_skips_the_frames_in_between() {
        let mut s = sub(Some(20.0));
        let t = Instant::now();
        assert_eq!(s.due(t).len(), 2);
        assert!(s.due(t + Duration::from_millis(20)).is_empty());
        assert!(s.due(t + Duration::from_millis(49)).is_empty());
        assert_eq!(s.due(t + Duration::from_millis(50)).len(), 2);
        // Late: sent at once, and the next interval counts from there.
        assert_eq!(s.due(t + Duration::from_millis(400)).len(), 2);
        assert!(s.due(t + Duration::from_millis(420)).is_empty());
    }

    #[test]
    fn a_new_subscription_sends_at_once_and_bad_rates_mean_no_limit() {
        let mut s = sub(Some(1.0));
        let t = Instant::now();
        assert_eq!(s.due(t).len(), 2);
        s.set(vec![UniverseId(3)], Some(1.0), false);
        assert_eq!(s.due(t).len(), 1);
        for bad in [Some(0.0), Some(-3.0), Some(f32::NAN), Some(f32::INFINITY)] {
            let mut s = sub(bad);
            assert_eq!(s.due(t).len(), 2);
            assert_eq!(s.due(t).len(), 2, "{bad:?}");
        }
    }

    #[test]
    fn nothing_is_sent_without_universes_and_each_connection_has_its_own_clock() {
        let mut none = DmxSubscription::default();
        assert!(none.due(Instant::now()).is_empty());
        let (mut slow, mut fast) = (sub(Some(1.0)), sub(None));
        let t = Instant::now();
        slow.due(t);
        fast.due(t);
        assert!(slow.due(t).is_empty());
        assert_eq!(fast.due(t).len(), 2);
    }
}
