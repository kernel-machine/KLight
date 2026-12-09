//! WebSocket server. Talks to the engine only through the command queue and
//! the published snapshots, so it can never block the tick loop.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::{Duration, Instant, UNIX_EPOCH};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Query, State};
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use crossbeam_channel::{Receiver, Sender};
use futures_util::{SinkExt, StreamExt};
use klight_engine_core::EngineShared;
use klight_model::{
    ClientId, Command, CommandEnvelope, CommandResult, CommandSource, UniverseId, WidgetId,
};
use serde::Serialize;
use tokio::sync::{mpsc, oneshot};

mod crash;

use crate::library::{LibraryError, LiveLibrary};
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
    /// Number of previous show versions retained on saves.
    pub keep_backups: usize,
    /// Fixture definitions available for patching.
    pub library: Arc<LiveLibrary>,
    /// The application's own settings (SPEC §12.1), global to every show.
    pub settings: Arc<crate::settings::SettingsStore>,
    /// Path autosaves and runtime state writes currently use.
    pub show_path: Arc<RwLock<PathBuf>>,
    /// Serializes filesystem transactions with autosave without blocking status readers.
    pub transaction_lock: Arc<Mutex<()>>,
    /// Original path used to derive the supervisor's active-show pointer.
    pub startup_show_path: PathBuf,
    /// Visible warning when the active show was recovered from a backup.
    pub show_recovery: Arc<RwLock<Option<ShowRecovery>>>,
    /// Where crash records are (SPEC §12.2); none: no crash reports.
    pub crash_dir: Option<PathBuf>,
    /// Where the engine log files are, for the log tail of a report.
    pub log_dir: Option<PathBuf>,
    /// Number of crash records and the newest one's time, kept up to date by
    /// the engine and by the handlers that delete; read for `SystemStatus`.
    pub crashes: Arc<CrashTally>,
}

/// What `SystemStatus` says about the crash records (SPEC §12.2).
#[derive(Debug, Default)]
pub struct CrashTally {
    pub count: AtomicU32,
    /// Unix ms of the newest record; 0 when there is none.
    pub latest_ms: AtomicU64,
}

impl CrashTally {
    /// Reads the crash folder again (a directory listing: not on the tick).
    pub fn refresh(&self, dir: &std::path::Path) {
        let (n, latest) = klight_persist::crash::tally(dir);
        self.count.store(n, Ordering::Relaxed);
        self.latest_ms.store(latest.unwrap_or(0), Ordering::Relaxed);
    }
}

pub type StatusFn = Arc<dyn Fn() -> SystemStatus + Send + Sync>;
pub type MidiInFn = Arc<dyn Fn(ClientId, &str, &[u8]) + Send + Sync>;
pub type KeyInFn = Arc<dyn Fn(ClientId, &str, [bool; 3], bool) + Send + Sync>;
pub type LearnFn = Arc<dyn Fn(ClientId) + Send + Sync>;
pub type PortsFn = Arc<dyn Fn() -> Vec<SerialPortInfo> + Send + Sync>;
pub type ArtNetNodesFn = Arc<dyn Fn() -> Vec<ArtNetNodeInfo> + Send + Sync>;
pub type TakeoversFn = Arc<dyn Fn() -> Vec<TakeoverInfo> + Send + Sync>;
/// Shows a probe on a device; `Err` is a reason to show the user.
pub type ProbeFn = Arc<dyn Fn(&str, ProfileProbe) -> Result<(), String> + Send + Sync>;
pub type ProbeEndFn = Arc<dyn Fn(&str) + Send + Sync>;
pub type InputProfilesFn = Arc<dyn Fn() -> Vec<InputProfileInfo> + Send + Sync>;

/// Saves a user profile; the id is checked by the hook. `Err` carries what to tell the user.
pub type SaveProfileFn =
    Arc<dyn Fn(&str, InputProfileDraft) -> Result<InputProfileInfo, String> + Send + Sync>;
/// Deletes a user profile; `Ok(false)` when there was none.
pub type DeleteProfileFn = Arc<dyn Fn(&str) -> Result<bool, String> + Send + Sync>;
/// The TOML text of a profile of any origin.
pub type ProfileTomlFn = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// What the engine does for the profile editor of the UI.
#[derive(Clone)]
pub struct UserProfileHooks {
    pub save: SaveProfileFn,
    pub delete: DeleteProfileFn,
    pub toml: ProfileTomlFn,
}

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
    pub user_profiles: Option<UserProfileHooks>,
    /// Profile wizard: raw bytes to a controller, and the end of the test.
    pub probe: Option<ProbeFn>,
    pub probe_end: Option<ProbeEndFn>,
    /// Faders still travelling to the value of their widget (soft takeover).
    pub takeovers: Option<TakeoversFn>,
    /// The sandbox (SPEC §8.5); `None` in engines built without one.
    pub sandbox: Option<Arc<dyn SandboxControl>>,
}

const CLIENT_QUEUE: usize = 1024;
const ENGINE_COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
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

/// Devices one client may probe at once.
const MAX_PROBED_DEVICES: usize = 8;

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
    /// A viewer that sees the sandbox of whoever has one open (SPEC §8.5).
    follows_sandbox: AtomicBool,
}

impl ClientHandle {
    /// This client is shown the sandbox that `owner` has open.
    fn sees_sandbox_of(&self, id: ClientId, owner: ClientId) -> bool {
        id == owner || self.follows_sandbox.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
struct Hub {
    clients: Mutex<BTreeMap<ClientId, Arc<ClientHandle>>>,
    pending: Mutex<HashMap<u64, PendingCommand>>,
    show_switching: Mutex<bool>,
    next_cmd: AtomicU64,
    next_client: AtomicU32,
}

enum PendingCommand {
    Client { client: ClientId, id: u64 },
    Http(std::sync::mpsc::Sender<CommandResult>),
}

struct LocalCommandError {
    status: axum::http::StatusCode,
    message: String,
    submitted: bool,
}

impl LocalCommandError {
    fn into_pair(self) -> (axum::http::StatusCode, String) {
        (self.status, self.message)
    }
}

struct ShowSwitchGuard(Arc<Hub>);

impl Drop for ShowSwitchGuard {
    fn drop(&mut self) {
        match self.0.show_switching.lock() {
            Ok(mut switching) => *switching = false,
            Err(error) => tracing::error!("cannot unlock show switching: {error}"),
        }
    }
}

fn begin_show_switch(hub: Arc<Hub>) -> Result<ShowSwitchGuard, String> {
    let mut switching = hub
        .show_switching
        .lock()
        .map_err(|_| "show switching state is unavailable".to_string())?;
    if *switching {
        return Err("another show switch is already in progress".into());
    }
    *switching = true;
    Ok(ShowSwitchGuard(hub.clone()))
}

fn send_local_command(s: &AppState, command: Command) -> Result<CommandResult, LocalCommandError> {
    let (result_tx, result_rx) = std::sync::mpsc::channel();
    let command_id = s.hub.next_cmd.fetch_add(1, Ordering::Relaxed) + 1;
    if let Ok(mut pending) = s.hub.pending.lock() {
        pending.insert(command_id, PendingCommand::Http(result_tx));
    } else {
        return Err(LocalCommandError {
            status: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            message: "cannot queue show command result".into(),
            submitted: false,
        });
    }
    let envelope = CommandEnvelope {
        id: command_id,
        source: CommandSource::LocalUi,
        command,
    };
    if let Err(error) = s.commands.send_timeout(envelope, ENGINE_COMMAND_TIMEOUT) {
        if let Ok(mut pending) = s.hub.pending.lock() {
            pending.remove(&command_id);
        }
        let (status, message) = match error {
            crossbeam_channel::SendTimeoutError::Timeout(_) => (
                axum::http::StatusCode::GATEWAY_TIMEOUT,
                "engine command queue did not accept the show command before timeout".into(),
            ),
            crossbeam_channel::SendTimeoutError::Disconnected(_) => (
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                "engine is not accepting show commands".into(),
            ),
        };
        return Err(LocalCommandError {
            status,
            message,
            submitted: false,
        });
    }
    result_rx
        .recv_timeout(ENGINE_COMMAND_TIMEOUT)
        .map_err(|error| {
            if let Ok(mut pending) = s.hub.pending.lock() {
                pending.remove(&command_id);
            }
            LocalCommandError {
                status: axum::http::StatusCode::GATEWAY_TIMEOUT,
                message: match error {
                    std::sync::mpsc::RecvTimeoutError::Timeout => {
                        "engine did not report the show command result before timeout".into()
                    }
                    std::sync::mpsc::RecvTimeoutError::Disconnected => {
                        "engine did not report the show command result".into()
                    }
                },
                submitted: true,
            }
        })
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
                    match target {
                        Some(PendingCommand::Client { client, id }) => {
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
                        Some(PendingCommand::Http(reply)) => {
                            let _ = reply.send(r);
                        }
                        None => {}
                    }
                }
            })?;
    }

    tokio::spawn(broadcast_loop(state.clone()));

    let mut app = Router::new()
        .route("/ws", get(ws_handler))
        .route("/api/health", get(health))
        .route("/api/settings", get(settings_get).put(settings_put))
        .route(
            "/api/crash-reports",
            get(crash::list).delete(crash::delete_all),
        )
        .route(
            "/api/crash-reports/{id}",
            get(crash::get_one).delete(crash::delete_one),
        )
        .route("/api/crash-reports/{id}/download", get(crash::download))
        .route("/api/library", get(library))
        .route("/api/library/definition", get(library_definition))
        .route("/api/library/qxf", get(library_qxf))
        .route(
            "/api/library/user/{id}",
            put(library_save_user).delete(library_delete_user),
        )
        .route("/api/runtime", get(runtime_state))
        .route("/api/show/backups", get(show_backups))
        .route("/api/show/open", get(open_show))
        .route("/api/show/backup", get(open_backup))
        .route("/api/show/new", post(new_show))
        .route("/api/show/import", post(import_show))
        .route("/api/show/restore-copy", post(restore_backup_copy))
        .route("/api/show/path", put(activate_show_path))
        .route("/api/show/save-as", post(save_show_as))
        .route("/api/ports", get(ports))
        .route("/api/artnet/nodes", get(artnet_nodes))
        .route("/api/input-profiles", get(input_profiles))
        .route(
            "/api/input-profiles/user/{id}",
            put(save_user_profile).delete(delete_user_profile),
        )
        .route("/api/input-profiles/{id}/toml", get(profile_toml));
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
        .layer(axum::middleware::map_response(revalidate_html))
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

fn forbidden_profile_editing() -> axum::response::Response {
    (
        axum::http::StatusCode::FORBIDDEN,
        "editing controller profiles requires a full-permission local client",
    )
        .into_response()
}

async fn save_user_profile(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(draft): Json<InputProfileDraft>,
) -> axum::response::Response {
    if !local_only(addr, s.config.local_permission) {
        return forbidden_profile_editing();
    }
    let Some(hooks) = s.hooks.user_profiles.clone() else {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    };
    match tokio::task::spawn_blocking(move || (hooks.save)(&id, draft)).await {
        Ok(Ok(info)) => Json(info).into_response(),
        Ok(Err(error)) => (axum::http::StatusCode::BAD_REQUEST, error).into_response(),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("profile task failed: {error}"),
        )
            .into_response(),
    }
}

async fn delete_user_profile(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> axum::response::Response {
    if !local_only(addr, s.config.local_permission) {
        return forbidden_profile_editing();
    }
    let Some(hooks) = s.hooks.user_profiles.clone() else {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    };
    match tokio::task::spawn_blocking(move || (hooks.delete)(&id)).await {
        Ok(Ok(true)) => axum::http::StatusCode::NO_CONTENT.into_response(),
        Ok(Ok(false)) => axum::http::StatusCode::NOT_FOUND.into_response(),
        Ok(Err(error)) => (axum::http::StatusCode::BAD_REQUEST, error).into_response(),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("profile task failed: {error}"),
        )
            .into_response(),
    }
}

async fn profile_toml(
    State(s): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> axum::response::Response {
    let text = s.hooks.user_profiles.as_ref().and_then(|h| (h.toml)(&id));
    match text {
        Some(text) => (
            [(
                axum::http::header::CONTENT_TYPE,
                "text/plain; charset=utf-8",
            )],
            text,
        )
            .into_response(),
        None => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}

async fn runtime_state(State(s): State<AppState>) -> impl IntoResponse {
    Json(s.shared.snapshot.load().as_ref().clone())
}

#[derive(Debug, Serialize)]
struct BackupInfo {
    id: String,
    path: String,
    modified_ms: Option<u64>,
    size_bytes: u64,
    valid: bool,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct OpenShowResponse {
    show: klight_model::Show,
    path: String,
    recovered_from: Option<ShowRecovery>,
    problems: Vec<String>,
}

#[derive(Debug, serde::Deserialize)]
struct ShowPathRequest {
    path: String,
    #[serde(default)]
    overwrite: bool,
}

#[derive(Debug, serde::Deserialize)]
struct NewShowRequest {
    name: String,
    path: String,
}

#[derive(Debug, serde::Deserialize)]
struct RestoreCopyRequest {
    id: String,
    path: String,
}

#[derive(Debug, Serialize)]
struct ShowPathResponse {
    path: String,
}

fn file_modified_ms(path: &std::path::Path) -> Option<u64> {
    std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX))
}

fn local_only(addr: SocketAddr, permission: Permission) -> bool {
    let loopback = match addr.ip() {
        IpAddr::V4(ip) => ip.is_loopback(),
        IpAddr::V6(ip) => {
            ip.is_loopback() || ip.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    };
    loopback && permission == Permission::Full
}

fn forbidden_show_management() -> axum::response::Response {
    (
        axum::http::StatusCode::FORBIDDEN,
        "show file management requires a full-permission local client",
    )
        .into_response()
}

fn backup_fingerprint(path: &std::path::Path) -> Result<String, String> {
    let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    if metadata.len() <= klight_persist::MAX_FILE_BYTES {
        std::fs::read(path)
            .map_err(|error| error.to_string())?
            .hash(&mut hasher);
    } else {
        metadata.len().hash(&mut hasher);
    }
    let modified_ns = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_nanos());
    Ok(format!(
        "{:016x}-{}-{modified_ns}",
        hasher.finish(),
        metadata.len()
    ))
}

fn current_show_path(s: &AppState) -> PathBuf {
    s.config
        .show_path
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

fn save_outgoing_show(
    s: &AppState,
    path: &std::path::Path,
    show: &klight_model::Show,
) -> Result<(), klight_persist::PersistError> {
    if !path.exists() {
        if s.shared.show_seq.load(Ordering::Acquire) == 0 {
            return Ok(());
        }
        return klight_persist::save_show(path, show, s.config.keep_backups);
    }
    let changed = match klight_persist::load_show(path) {
        Ok(loaded) => loaded.show != *show,
        Err(_) => true,
    };
    if changed {
        klight_persist::save_show(path, show, s.config.keep_backups)?;
    }
    Ok(())
}

fn save_new_show_locked(
    s: &AppState,
    path: &std::path::Path,
    show: &klight_model::Show,
) -> Result<(), (axum::http::StatusCode, String)> {
    if path == current_show_path(s) || path.exists() {
        return Err((
            axum::http::StatusCode::CONFLICT,
            "destination must be a new file and cannot be the active show".into(),
        ));
    }
    klight_persist::save_show(path, show, s.config.keep_backups).map_err(|error| {
        (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            error.to_string(),
        )
    })
}

fn activate_new_show(
    s: &AppState,
    path: &std::path::Path,
    show: &klight_model::Show,
) -> Result<OpenShowResponse, (axum::http::StatusCode, String)> {
    if !path.is_absolute() {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            "show path must be absolute".into(),
        ));
    }
    {
        let _transaction = s
            .config
            .transaction_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        save_new_show_locked(s, path, show)?;
    }
    activate_saved_new_show(s, path)
}

fn activate_saved_new_show(
    s: &AppState,
    path: &std::path::Path,
) -> Result<OpenShowResponse, (axum::http::StatusCode, String)> {
    match activate_show_path_blocking(s, path) {
        Ok(opened) => Ok(opened),
        Err(error) => {
            if let Err(remove_error) = std::fs::remove_file(path) {
                tracing::error!(
                    "cannot clean up unactivated show {}: {remove_error}",
                    path.display()
                );
            }
            Err(error)
        }
    }
}

async fn show_backups(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
) -> axum::response::Response {
    if !local_only(addr, s.config.local_permission) {
        return forbidden_show_management();
    }
    let result = tokio::task::spawn_blocking(move || {
        let _transaction = s
            .config
            .transaction_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = current_show_path(&s);
        let mut backups = Vec::new();
        for backup in klight_persist::list_backups(&path).iter() {
            let metadata = std::fs::metadata(backup).map_err(|error| {
                (
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    format!("cannot inspect backup {}: {error}", backup.display()),
                )
            })?;
            let parse = if metadata.len() <= klight_persist::MAX_FILE_BYTES {
                std::fs::read(backup)
                    .map_err(|error| error.to_string())
                    .and_then(|bytes| {
                        klight_persist::parse_show_bytes(&bytes)
                            .map(|_| ())
                            .map_err(|error| error.to_string())
                    })
            } else {
                Err(format!("file too large ({} bytes)", metadata.len()))
            };
            let id = backup_fingerprint(backup).map_err(|error| {
                (
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    format!("cannot fingerprint backup {}: {error}", backup.display()),
                )
            })?;
            backups.push(BackupInfo {
                id,
                path: backup.display().to_string(),
                modified_ms: file_modified_ms(backup),
                size_bytes: metadata.len(),
                valid: parse.is_ok(),
                error: parse.err(),
            });
        }
        Ok::<_, (axum::http::StatusCode, String)>(backups)
    })
    .await;
    match result {
        Ok(Ok(backups)) => Json(backups).into_response(),
        Ok(Err((status, error))) => (status, error).into_response(),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("backup listing task failed: {error}"),
        )
            .into_response(),
    }
}

/// The page names the hashed script files of the UI, so it must be asked for
/// again every time: without this a browser (the desktop window included) may
/// reuse a stale copy for a while after the app was updated and keep the old UI.
async fn revalidate_html(mut response: axum::response::Response) -> axum::response::Response {
    let is_html = response
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"));
    if is_html {
        response.headers_mut().insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-cache"),
        );
    }
    response
}

async fn open_show(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> axum::response::Response {
    if !local_only(addr, s.config.local_permission) {
        return forbidden_show_management();
    }
    let Some(path) = query.get("path").map(PathBuf::from) else {
        return (axum::http::StatusCode::BAD_REQUEST, "missing show path").into_response();
    };
    if !path.is_absolute() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            "show path must be absolute",
        )
            .into_response();
    }
    let result = tokio::task::spawn_blocking(move || {
        let _transaction = s
            .config
            .transaction_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        klight_persist::load_show(&path)
            .map(|loaded| {
                let recovered_from = loaded.from_backup.as_ref().map(|backup| ShowRecovery {
                    backup_path: backup.display().to_string(),
                    modified_ms: file_modified_ms(backup),
                    reason: loaded
                        .problems
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "the main show file could not be loaded".into()),
                });
                OpenShowResponse {
                    show: loaded.show,
                    path: path.display().to_string(),
                    recovered_from,
                    problems: loaded.problems,
                }
            })
            .map_err(|error| error.to_string())
    })
    .await;
    match result {
        Ok(Ok(opened)) => Json(opened).into_response(),
        Ok(Err(error)) => (axum::http::StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("show open task failed: {error}"),
        )
            .into_response(),
    }
}

async fn open_backup(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> axum::response::Response {
    if !local_only(addr, s.config.local_permission) {
        return forbidden_show_management();
    }
    let Some(id) = query.get("id") else {
        return (axum::http::StatusCode::BAD_REQUEST, "invalid backup id").into_response();
    };
    let id = id.clone();
    let result = tokio::task::spawn_blocking(move || {
        let _transaction = s
            .config
            .transaction_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let backups = klight_persist::list_backups(&current_show_path(&s));
        let Some(path) = backups
            .iter()
            .find(|path| backup_fingerprint(path).as_ref() == Ok(&id))
        else {
            return Err((axum::http::StatusCode::NOT_FOUND, "backup not found".into()));
        };
        let size = std::fs::metadata(path)
            .map_err(|error| {
                (
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    error.to_string(),
                )
            })?
            .len();
        if size > klight_persist::MAX_FILE_BYTES {
            return Err((
                axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                format!("file too large ({size} bytes)"),
            ));
        }
        let bytes = std::fs::read(path).map_err(|error| {
            (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                error.to_string(),
            )
        })?;
        klight_persist::parse_show_bytes(&bytes)
            .map(Json)
            .map_err(|error| {
                (
                    axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                    error.to_string(),
                )
            })
    })
    .await;
    match result {
        Ok(Ok(show)) => show.into_response(),
        Ok(Err((status, error))) => (status, error).into_response(),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("backup open task failed: {error}"),
        )
            .into_response(),
    }
}

async fn import_show(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
    request: axum::http::Request<axum::body::Body>,
) -> axum::response::Response {
    if !local_only(addr, s.config.local_permission) {
        return forbidden_show_management();
    }
    let is_json = request
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
    if !is_json {
        return (
            axum::http::StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "show imports require application/json",
        )
            .into_response();
    }
    let body =
        match axum::body::to_bytes(request.into_body(), klight_persist::MAX_FILE_BYTES as usize)
            .await
        {
            Ok(body) => body,
            Err(error) => {
                return (axum::http::StatusCode::PAYLOAD_TOO_LARGE, error.to_string())
                    .into_response()
            }
        };
    let Some(path) = query.get("path").map(PathBuf::from) else {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            "missing destination path",
        )
            .into_response();
    };
    if !path.is_absolute() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            "import destination must be an absolute path",
        )
            .into_response();
    }
    match tokio::task::spawn_blocking(move || {
        let show = klight_persist::parse_show_bytes(&body).map_err(|error| {
            (
                axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                error.to_string(),
            )
        })?;
        activate_new_show(&s, &path, &show)
    })
    .await
    {
        Ok(Ok(opened)) => Json(opened).into_response(),
        Ok(Err((status, error))) => (status, error).into_response(),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("import task failed: {error}"),
        )
            .into_response(),
    }
}

async fn new_show(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    Json(request): Json<NewShowRequest>,
) -> axum::response::Response {
    if !local_only(addr, s.config.local_permission) {
        return forbidden_show_management();
    }
    let path = PathBuf::from(request.path);
    if request.name.trim().is_empty() || !path.is_absolute() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            "new show needs a name and an absolute file path",
        )
            .into_response();
    }
    let mut show = klight_model::Show::new(request.name.trim());
    show.universes.push(klight_model::Universe {
        id: klight_model::UniverseId(1),
        name: "Universe 1".into(),
        output: None,
    });
    match tokio::task::spawn_blocking(move || activate_new_show(&s, &path, &show)).await {
        Ok(Ok(opened)) => Json(opened).into_response(),
        Ok(Err((status, error))) => (status, error).into_response(),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("new-show task failed: {error}"),
        )
            .into_response(),
    }
}

async fn restore_backup_copy(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    Json(request): Json<RestoreCopyRequest>,
) -> axum::response::Response {
    if !local_only(addr, s.config.local_permission) {
        return forbidden_show_management();
    }
    let path = PathBuf::from(request.path);
    if !path.is_absolute() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            "restore destination must be an absolute file path",
        )
            .into_response();
    }
    let result = tokio::task::spawn_blocking(move || {
        let backup_result = {
            let _transaction = s
                .config
                .transaction_lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let current = current_show_path(&s);
            let backups = klight_persist::list_backups(&current);
            let Some(backup) = backups
                .iter()
                .find(|backup| backup_fingerprint(backup).as_ref() == Ok(&request.id))
            else {
                return Err((axum::http::StatusCode::NOT_FOUND, "backup not found".into()));
            };
            let size = std::fs::metadata(backup)
                .map_err(|error| {
                    (
                        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                        error.to_string(),
                    )
                })?
                .len();
            if size > klight_persist::MAX_FILE_BYTES {
                return Err((
                    axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                    format!("file too large ({size} bytes)"),
                ));
            }
            let bytes = std::fs::read(backup).map_err(|error| {
                (
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    error.to_string(),
                )
            })?;
            let show = klight_persist::parse_show_bytes(&bytes).map_err(|error| {
                (
                    axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                    error.to_string(),
                )
            })?;
            save_new_show_locked(&s, &path, &show)?;
            Ok(())
        };
        backup_result?;
        activate_saved_new_show(&s, &path)
    })
    .await;
    match result {
        Ok(Ok(opened)) => Json(opened).into_response(),
        Ok(Err((status, error))) => (status, error).into_response(),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("restore task failed: {error}"),
        )
            .into_response(),
    }
}

async fn activate_show_path(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    Json(request): Json<ShowPathRequest>,
) -> axum::response::Response {
    if !local_only(addr, s.config.local_permission) {
        return forbidden_show_management();
    }
    let path = PathBuf::from(request.path);
    if !path.is_absolute() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            "show path must be absolute",
        )
            .into_response();
    }
    let result = tokio::task::spawn_blocking(move || activate_show_path_blocking(&s, &path)).await;
    match result {
        Ok(Ok(opened)) => Json(opened).into_response(),
        Ok(Err((status, error))) => (status, error).into_response(),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("show switch task failed: {error}"),
        )
            .into_response(),
    }
}

fn activate_show_path_blocking(
    s: &AppState,
    path: &std::path::Path,
) -> Result<OpenShowResponse, (axum::http::StatusCode, String)> {
    let _switch_guard = begin_show_switch(s.hub.clone())
        .map_err(|error| (axum::http::StatusCode::CONFLICT, error))?;
    let _transaction = s
        .config
        .transaction_lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let previous_path = current_show_path(s);
    let previous_mode = s.shared.snapshot.load().state.mode;
    let mut mode_changed = false;
    let mut engine_changed = false;
    let mut previous_show = None;
    let result = (|| {
        let barrier = match send_local_command(
            s,
            Command::SetMode {
                mode: klight_model::OperatingMode::Design,
                pin: None,
            },
        ) {
            Ok(barrier) => {
                mode_changed = previous_mode == klight_model::OperatingMode::Show;
                barrier
            }
            Err(error) => {
                mode_changed =
                    previous_mode == klight_model::OperatingMode::Show && error.submitted;
                return Err(error.into_pair());
            }
        };
        if let Err(error) = barrier.result {
            return Err((axum::http::StatusCode::CONFLICT, error.to_string()));
        }
        let current_show = s.shared.show.load_full();
        save_outgoing_show(s, &previous_path, &current_show).map_err(|error| {
            (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                error.to_string(),
            )
        })?;
        previous_show = Some(current_show.as_ref().clone());
        let loaded = klight_persist::load_show(path).map_err(|error| {
            (
                axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                error.to_string(),
            )
        })?;
        let result = match send_local_command(
            s,
            Command::LoadShow {
                show: Box::new(loaded.show.clone()),
            },
        ) {
            Ok(result) => {
                engine_changed = true;
                result
            }
            Err(error) => {
                engine_changed = error.submitted;
                return Err(error.into_pair());
            }
        };
        if let Err(error) = result.result {
            return Err((axum::http::StatusCode::CONFLICT, error.to_string()));
        }
        let ticks_after_result = s.shared.stats.ticks.load(Ordering::Acquire);
        let deadline = Instant::now() + Duration::from_secs(10);
        while s.shared.stats.ticks.load(Ordering::Acquire) <= ticks_after_result {
            if Instant::now() >= deadline {
                return Err((
                    axum::http::StatusCode::GATEWAY_TIMEOUT,
                    "engine did not publish the switched show before timeout".into(),
                ));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        klight_persist::save_active_show_path(&s.config.startup_show_path, path).map_err(
            |error| {
                (
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    error.to_string(),
                )
            },
        )?;
        *s.config
            .show_path
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = path.to_owned();
        engine_changed = false;
        mode_changed = false;
        let recovered_from = loaded.from_backup.as_ref().map(|backup| ShowRecovery {
            backup_path: backup.display().to_string(),
            modified_ms: file_modified_ms(backup),
            reason: loaded
                .problems
                .first()
                .cloned()
                .unwrap_or_else(|| "the main show file could not be loaded".into()),
        });
        *s.config
            .show_recovery
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = recovered_from.clone();
        Ok(OpenShowResponse {
            show: loaded.show,
            path: path.display().to_string(),
            recovered_from,
            problems: loaded.problems,
        })
    })();

    if result.is_err() {
        if engine_changed {
            if let Some(show) = previous_show {
                match send_local_command(
                    s,
                    Command::LoadShow {
                        show: Box::new(show),
                    },
                ) {
                    Ok(result) => {
                        if let Err(error) = result.result {
                            tracing::error!(
                                "failed to restore previous show after switch failure: {error}"
                            );
                        }
                    }
                    Err(error) => {
                        tracing::error!(
                            "failed to restore previous show after switch failure: {}",
                            error.message
                        )
                    }
                }
            }
        }
        if mode_changed {
            if let Err(error) = send_local_command(
                s,
                Command::SetMode {
                    mode: previous_mode,
                    pin: None,
                },
            ) {
                tracing::error!(
                    "failed to restore operating mode after show switch failure: {}",
                    error.message
                );
            }
        }
    }
    result
}

async fn save_show_as(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    Json(request): Json<ShowPathRequest>,
) -> axum::response::Response {
    if !local_only(addr, s.config.local_permission) {
        return forbidden_show_management();
    }
    let path = PathBuf::from(request.path);
    if path.as_os_str().is_empty() || path.is_dir() || !path.is_absolute() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            "invalid show file path",
        )
            .into_response();
    }
    let result =
        tokio::task::spawn_blocking(move || save_show_as_blocking(&s, &path, request.overwrite))
            .await;
    match result {
        Ok(Ok(response)) => Json(response).into_response(),
        Ok(Err((status, error))) => (status, error).into_response(),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("save-as task failed: {error}"),
        )
            .into_response(),
    }
}

fn save_show_as_blocking(
    s: &AppState,
    path: &std::path::Path,
    overwrite: bool,
) -> Result<ShowPathResponse, (axum::http::StatusCode, String)> {
    let _switch_guard = begin_show_switch(s.hub.clone())
        .map_err(|error| (axum::http::StatusCode::CONFLICT, error))?;
    let _transaction = s
        .config
        .transaction_lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let current_path = current_show_path(s);
    if path.exists() && path != current_path && !overwrite {
        return Err((
            axum::http::StatusCode::CONFLICT,
            "destination exists; explicit overwrite confirmation is required".into(),
        ));
    }
    let previous_mode = s.shared.snapshot.load().state.mode;
    let existed = path.exists();
    let existing_contents = if existed {
        Some(std::fs::read(path).map_err(|error| {
            (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                format!("cannot read existing destination: {error}"),
            )
        })?)
    } else {
        None
    };
    let result = (|| {
        let barrier = send_local_command(
            s,
            Command::SetMode {
                mode: previous_mode,
                pin: None,
            },
        )
        .map_err(LocalCommandError::into_pair)?;
        if let Err(error) = barrier.result {
            return Err((axum::http::StatusCode::CONFLICT, error.to_string()));
        }
        let show = s.shared.show.load_full();
        klight_persist::save_show(path, &show, s.config.keep_backups).map_err(|error| {
            (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                error.to_string(),
            )
        })?;
        if let Err(error) = klight_persist::save_active_show_path(&s.config.startup_show_path, path)
        {
            if let Some(contents) = &existing_contents {
                if let Err(restore_error) = klight_persist::write_atomic(path, contents) {
                    tracing::error!(
                        "cannot roll back failed Save As destination {}: {restore_error}",
                        path.display()
                    );
                }
            } else if let Err(remove_error) = std::fs::remove_file(path) {
                tracing::error!(
                    "cannot clean up incomplete Save As file {}: {remove_error}",
                    path.display()
                );
            }
            return Err((
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                error.to_string(),
            ));
        }
        *s.config
            .show_path
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = path.to_owned();
        *s.config
            .show_recovery
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        Ok(ShowPathResponse {
            path: path.display().to_string(),
        })
    })();
    result
}

fn settings_view(s: &AppState) -> crate::settings::SettingsView {
    let folder = s.config.library.folder();
    crate::settings::SettingsView {
        settings: s.config.settings.get(),
        folder: folder.report,
        folder_error: folder.error,
        persistent: s.config.settings.persistent(),
        version: crate::VERSION.to_owned(),
    }
}

async fn settings_get(State(s): State<AppState>) -> impl IntoResponse {
    Json(settings_view(&s))
}

/// Why a settings change was not made.
enum SettingsChangeError {
    Library(LibraryError),
    Save(crate::settings::SettingsError),
}

/// Reads the folder, saves the settings, then applies the folder: a folder
/// that cannot be read is never saved, and a failed save leaves the library
/// as it was. One change at a time (`change_lock`), so concurrent changes
/// cannot leave the library and the file disagreeing. Blocking (disk).
fn change_settings(
    library: &LiveLibrary,
    store: &crate::settings::SettingsStore,
    mut new: crate::settings::AppSettings,
) -> Result<(), SettingsChangeError> {
    let _change = store.change_lock();
    let folder = match new.fixture_folder.as_deref() {
        None => None,
        // Saved absolute: a later start may run from another directory.
        Some(path) => {
            let path = std::path::absolute(path)
                .map_err(|_| LibraryError::NotAFolder(path.to_owned()))
                .map_err(SettingsChangeError::Library)?;
            new.fixture_folder = Some(path.display().to_string());
            Some(LiveLibrary::read_folder(&path).map_err(SettingsChangeError::Library)?)
        }
    };
    store.set(new).map_err(SettingsChangeError::Save)?;
    library.apply_folder(folder);
    Ok(())
}

/// Saves the settings and applies them at once: a new fixture folder is read
/// before the answer, so the answer says what it gave; sending the same
/// folder reads it again. Local full-permission client only (the folder is a
/// path of this machine).
async fn settings_put(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    Json(new): Json<crate::settings::AppSettings>,
) -> axum::response::Response {
    use axum::http::StatusCode;
    if !local_only(addr, s.config.local_permission) {
        return (
            StatusCode::FORBIDDEN,
            "changing the settings requires a full-permission local client",
        )
            .into_response();
    }
    let mut new = new;
    new.fixture_folder = new
        .fixture_folder
        .map(|f| f.trim().to_owned())
        .filter(|f| !f.is_empty());
    let library = s.config.library.clone();
    let store = s.config.settings.clone();
    match tokio::task::spawn_blocking(move || change_settings(&library, &store, new)).await {
        Ok(Ok(())) => Json(settings_view(&s)).into_response(),
        Ok(Err(SettingsChangeError::Library(error))) => library_error(error),
        Ok(Err(SettingsChangeError::Save(error))) => {
            (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()
        }
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("changing the settings failed: {error}"),
        )
            .into_response(),
    }
}

async fn library(State(s): State<AppState>) -> impl IntoResponse {
    Json(s.config.library.entries())
}

async fn library_definition(
    State(s): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<HashMap<String, String>>,
) -> axum::response::Response {
    let key = q.get("key").map(String::as_str).unwrap_or("");
    match s.config.library.get(key) {
        Some((d, _)) => Json(d).into_response(),
        None => (
            axum::http::StatusCode::NOT_FOUND,
            "unknown fixture definition",
        )
            .into_response(),
    }
}

/// Export of any definition as a QLC+ `.qxf` file.
async fn library_qxf(
    State(s): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<HashMap<String, String>>,
) -> axum::response::Response {
    let key = q.get("key").map(String::as_str).unwrap_or("");
    match s.config.library.get(key) {
        Some((d, _)) => (
            [(axum::http::header::CONTENT_TYPE, "application/xml")],
            klight_fixtures::write_qxf(&d),
        )
            .into_response(),
        None => (
            axum::http::StatusCode::NOT_FOUND,
            "unknown fixture definition",
        )
            .into_response(),
    }
}

fn forbidden_library_edit() -> axum::response::Response {
    (
        axum::http::StatusCode::FORBIDDEN,
        "saving or deleting fixture definitions requires a full-permission local client",
    )
        .into_response()
}

fn library_error(error: LibraryError) -> axum::response::Response {
    use axum::http::StatusCode;
    match error {
        LibraryError::Invalid(issues) => (StatusCode::BAD_REQUEST, Json(issues)).into_response(),
        LibraryError::NotFound(_) => (StatusCode::NOT_FOUND, error.to_string()).into_response(),
        LibraryError::IdTaken(_) => (StatusCode::CONFLICT, error.to_string()).into_response(),
        LibraryError::NoUserDir => {
            (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response()
        }
        LibraryError::NotAFolder(_)
        | LibraryError::FolderUnreadable(_)
        | LibraryError::BadId(_)
        | LibraryError::IdMismatch { .. } => {
            (StatusCode::BAD_REQUEST, error.to_string()).into_response()
        }
        LibraryError::Io(_) => {
            (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()
        }
    }
}

async fn library_save_user(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(definition): Json<klight_model::FixtureDefinition>,
) -> axum::response::Response {
    if !local_only(addr, s.config.local_permission) {
        return forbidden_library_edit();
    }
    let library = s.config.library.clone();
    match tokio::task::spawn_blocking(move || library.save_user(&id, definition)).await {
        Ok(Ok(warnings)) => Json(warnings).into_response(),
        Ok(Err(error)) => library_error(error),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("save task failed: {error}"),
        )
            .into_response(),
    }
}

async fn library_delete_user(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(s): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> axum::response::Response {
    if !local_only(addr, s.config.local_permission) {
        return forbidden_library_edit();
    }
    let library = s.config.library.clone();
    match tokio::task::spawn_blocking(move || library.delete_user(&id)).await {
        Ok(Ok(())) => axum::http::StatusCode::NO_CONTENT.into_response(),
        Ok(Err(error)) => library_error(error),
        Err(error) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("delete task failed: {error}"),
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
        .filter(|(owner, _)| {
            s.hub
                .client(client)
                .is_some_and(|h| h.sees_sandbox_of(client, *owner))
        })
        .map_or_else(|| s.shared.clone(), |(_, shared)| shared)
}

fn full_snapshot(s: &AppState, client: ClientId) -> ServerMessage {
    snapshot_of(s, &view_of(s, client))
}

/// The state of one engine (the live, or a sandbox) in full.
fn snapshot_of(s: &AppState, shared: &EngineShared) -> ServerMessage {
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
    st.show_path = Some(current_show_path(s).display().to_string());
    st.crash_reports = s.config.crashes.count.load(Ordering::Relaxed);
    st.crash_latest_ms =
        Some(s.config.crashes.latest_ms.load(Ordering::Relaxed)).filter(|&t| t > 0);
    st.show_recovery = s
        .config
        .show_recovery
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    st
}

#[cfg(test)]
mod show_management_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use klight_model::Show;

    fn test_state(path: PathBuf) -> AppState {
        let show = Arc::new(Show::new("running"));
        let startup_show_path = path.clone();
        AppState {
            hub: Arc::new(Hub::default()),
            shared: Arc::new(EngineShared::new(show)),
            commands: crossbeam_channel::bounded(1).0,
            config: Arc::new(ApiConfig {
                bind: "127.0.0.1:0".parse().unwrap(),
                static_dir: None,
                tokens: Vec::new(),
                local_permission: Permission::Full,
                keep_backups: 10,
                library: Arc::new(LiveLibrary::empty()),
                settings: Arc::default(),
                show_path: Arc::new(RwLock::new(path)),
                transaction_lock: Arc::new(Mutex::new(())),
                startup_show_path,
                show_recovery: Arc::new(RwLock::new(None)),
                crash_dir: None,
                log_dir: None,
                crashes: Arc::default(),
            }),
            hooks: ApiHooks {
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
                takeovers: None,
            },
        }
    }

    /// A directory no other test (nor another run) uses. The time alone is not
    /// enough: its resolution is a microsecond on macOS, so tests started
    /// together got the same name.
    fn test_dir() -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let suffix = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "klight-api-show-{}-{suffix}-{n}",
            std::process::id()
        ));
        std::fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn test_dirs_never_collide_when_the_clock_is_coarse() {
        // Many in a row get the same timestamp on a coarse clock: the names
        // must still differ.
        let dirs: Vec<PathBuf> = (0..200).map(|_| test_dir()).collect();
        let names: std::collections::HashSet<_> = dirs.iter().collect();
        assert_eq!(names.len(), dirs.len());
        for d in dirs {
            let _ = std::fs::remove_dir(d);
        }
    }

    #[tokio::test]
    async fn local_show_management_surfaces_recovery_and_restores_to_a_copy() {
        let dir = test_dir();
        let path = dir.join("event.json");
        let mut old = Show::new("older");
        klight_persist::save_show(&path, &old, 3).unwrap();
        let mut state = test_state(path.clone());
        let (command_tx, command_rx) = crossbeam_channel::bounded(3);
        state.commands = command_tx;

        old.name = "current".into();
        klight_persist::save_show(&path, &old, 3).unwrap();
        state.shared.show.store(Arc::new(old));

        std::fs::write(&path, b"{truncated").unwrap();
        let response = open_show(
            ConnectInfo("127.0.0.1:1234".parse().unwrap()),
            State(state.clone()),
            Query(HashMap::from([("path".into(), path.display().to_string())])),
        )
        .await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let opened: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(opened["show"]["name"], "older");
        assert!(opened["recovered_from"]["modified_ms"].is_number());
        assert!(opened["recovered_from"]["reason"].as_str().is_some());

        let restored_path = dir.join("restored.json");
        let backup_id = backup_fingerprint(
            klight_persist::list_backups(&path)
                .first()
                .expect("the older show is retained as a backup"),
        )
        .unwrap();
        let hub = state.hub.clone();
        let shared = state.shared.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let engine_stop = stop.clone();
        let engine = std::thread::spawn(move || {
            while !engine_stop.load(Ordering::Relaxed) {
                match command_rx.recv_timeout(Duration::from_millis(2)) {
                    Ok(command) => {
                        match command.command {
                            Command::SetShowName { name } => {
                                let mut show = shared.show.load_full().as_ref().clone();
                                show.name = name;
                                shared.show.store(Arc::new(show));
                                shared.show_seq.fetch_add(1, Ordering::Release);
                            }
                            Command::LoadShow { show } => {
                                shared.show.store(Arc::new(*show));
                                shared.show_seq.fetch_add(1, Ordering::Release);
                            }
                            _ => {}
                        }
                        if let Ok(mut pending) = hub.pending.lock() {
                            if let Some(PendingCommand::Http(reply)) = pending.remove(&command.id) {
                                let _ = reply.send(CommandResult {
                                    id: command.id,
                                    source: command.source,
                                    result: Ok(klight_model::CommandOutcome {
                                        warnings: Vec::new(),
                                        show_seq: shared.show_seq.load(Ordering::Acquire),
                                    }),
                                });
                            }
                        }
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                }
                shared.stats.ticks.fetch_add(1, Ordering::Release);
            }
        });
        let response = restore_backup_copy(
            ConnectInfo("127.0.0.1:1234".parse().unwrap()),
            State(state.clone()),
            Json(RestoreCopyRequest {
                id: backup_id,
                path: restored_path.display().to_string(),
            }),
        )
        .await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let restored = klight_persist::load_show(&restored_path).unwrap();
        assert_eq!(restored.show.name, "older");
        assert_eq!(current_show_path(&state), restored_path);
        state
            .commands
            .try_send(CommandEnvelope {
                id: 900,
                source: CommandSource::LocalUi,
                command: Command::SetShowName {
                    name: "pending outgoing edit".into(),
                },
            })
            .unwrap();
        let response = activate_show_path(
            ConnectInfo("127.0.0.1:1234".parse().unwrap()),
            State(state.clone()),
            Json(ShowPathRequest {
                path: path.display().to_string(),
                overwrite: false,
            }),
        )
        .await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        assert_eq!(current_show_path(&state), path);
        assert_eq!(
            klight_persist::load_show(&restored_path).unwrap().show.name,
            "pending outgoing edit"
        );

        let response = show_backups(
            ConnectInfo("192.0.2.10:1234".parse().unwrap()),
            State(state),
        )
        .await;
        assert_eq!(response.status(), axum::http::StatusCode::FORBIDDEN);
        stop.store(true, Ordering::Relaxed);
        engine.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn show_management_requires_full_permission_and_recognizes_mapped_loopback() {
        let localhost = "127.0.0.1:1234".parse().unwrap();
        let mapped_loopback = "[::ffff:127.0.0.1]:1234".parse().unwrap();
        let remote = "192.0.2.10:1234".parse().unwrap();

        assert!(local_only(localhost, Permission::Full));
        assert!(local_only(mapped_loopback, Permission::Full));
        assert!(!local_only(localhost, Permission::PlaybackOnly));
        assert!(!local_only(localhost, Permission::ReadOnly));
        assert!(!local_only(remote, Permission::Full));
    }

    #[test]
    fn backup_fingerprint_follows_content_when_backup_order_changes() {
        let dir = test_dir();
        let path = dir.join("event.json");
        let mut show = Show::new("first");
        klight_persist::save_show(&path, &show, 3).unwrap();
        show.name = "second".into();
        klight_persist::save_show(&path, &show, 3).unwrap();
        let backups = klight_persist::list_backups(&path);
        let original_id = backup_fingerprint(backups.first().unwrap()).unwrap();

        show.name = "third".into();
        klight_persist::save_show(&path, &show, 3).unwrap();
        let backups = klight_persist::list_backups(&path);
        assert!(backups
            .iter()
            .any(|backup| backup_fingerprint(backup).as_ref() == Ok(&original_id)));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn identical_backup_contents_still_have_distinct_ids() {
        let dir = test_dir();
        let path = dir.join("event.json");
        let show = Show::new("same");
        klight_persist::save_show(&path, &show, 3).unwrap();
        klight_persist::save_show(&path, &show, 3).unwrap();
        klight_persist::save_show(&path, &show, 3).unwrap();

        let backups = klight_persist::list_backups(&path);
        assert_eq!(backups.len(), 2);
        let ids = backups
            .iter()
            .map(|backup| backup_fingerprint(backup).unwrap())
            .collect::<BTreeSet<_>>();
        assert_eq!(ids.len(), backups.len());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_new_show_activation_removes_the_created_file() {
        let dir = test_dir();
        let active = dir.join("active.json");
        let target = dir.join("new.json");
        let state = test_state(active);

        assert!(activate_new_show(&state, &target, &Show::new("new")).is_err());
        assert!(!target.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn disconnected_command_queue_is_not_marked_submitted() {
        let dir = test_dir();
        let state = test_state(dir.join("active.json"));
        let error = send_local_command(
            &state,
            Command::SetMode {
                mode: klight_model::OperatingMode::Design,
                pin: None,
            },
        )
        .unwrap_err();
        assert!(!error.submitted);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn profile_info(id: &str) -> InputProfileInfo {
        InputProfileInfo {
            id: id.into(),
            name: "Mine".into(),
            behaviors: Vec::new(),
            default_active: None,
            origin: InputProfileOrigin::User,
            source: None,
            tested_on_hardware: true,
        }
    }

    fn draft() -> InputProfileDraft {
        InputProfileDraft {
            name: "Mine".into(),
            source: None,
            tested_on_hardware: true,
            kind: ProfileKindDraft::OnOff { on: 127, off: 0 },
            simple_leds: Vec::new(),
            inactive_brightness: 0.2,
        }
    }

    /// Hooks that keep the saved ids; "bad" is refused with a reason.
    fn profile_state() -> (AppState, Arc<Mutex<Vec<String>>>) {
        let saved = Arc::new(Mutex::new(Vec::<String>::new()));
        let mut state = test_state(test_dir().join("show.json"));
        state.hooks.user_profiles = Some(UserProfileHooks {
            save: {
                let saved = saved.clone();
                Arc::new(move |id, _| {
                    if id == "bad" {
                        return Err("palette needs colors".into());
                    }
                    saved.lock().unwrap().push(id.to_owned());
                    Ok(profile_info(id))
                })
            },
            delete: {
                let saved = saved.clone();
                Arc::new(move |id| {
                    let mut s = saved.lock().unwrap();
                    let before = s.len();
                    s.retain(|i| i != id);
                    Ok(s.len() != before)
                })
            },
            toml: Arc::new(|id| (id == "known").then(|| "name = \"Known\"\n".to_owned())),
        });
        (state, saved)
    }

    const LOCAL: &str = "127.0.0.1:1234";
    const REMOTE: &str = "192.0.2.10:1234";

    async fn put_profile(state: &AppState, from: &str, id: &str) -> axum::http::StatusCode {
        save_user_profile(
            ConnectInfo(from.parse().unwrap()),
            State(state.clone()),
            axum::extract::Path(id.into()),
            Json(draft()),
        )
        .await
        .status()
    }

    #[tokio::test]
    async fn a_local_client_saves_and_deletes_user_profiles() {
        let (state, saved) = profile_state();
        assert_eq!(
            put_profile(&state, LOCAL, "mine").await,
            axum::http::StatusCode::OK
        );
        assert_eq!(*saved.lock().unwrap(), vec!["mine".to_owned()]);
        let delete = |id: &str, from: &str| {
            delete_user_profile(
                ConnectInfo(from.parse().unwrap()),
                State(state.clone()),
                axum::extract::Path(id.into()),
            )
        };
        assert_eq!(
            delete("mine", LOCAL).await.status(),
            axum::http::StatusCode::NO_CONTENT
        );
        assert_eq!(
            delete("mine", LOCAL).await.status(),
            axum::http::StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn a_refused_profile_is_a_400_with_the_reason() {
        let (state, saved) = profile_state();
        let response = save_user_profile(
            ConnectInfo(LOCAL.parse().unwrap()),
            State(state),
            axum::extract::Path("bad".into()),
            Json(draft()),
        )
        .await;
        assert_eq!(response.status(), axum::http::StatusCode::BAD_REQUEST);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&body[..], b"palette needs colors");
        assert!(saved.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn remote_clients_cannot_change_user_profiles() {
        let (state, saved) = profile_state();
        assert_eq!(
            put_profile(&state, REMOTE, "mine").await,
            axum::http::StatusCode::FORBIDDEN
        );
        let response = delete_user_profile(
            ConnectInfo(REMOTE.parse().unwrap()),
            State(state.clone()),
            axum::extract::Path("mine".into()),
        )
        .await;
        assert_eq!(response.status(), axum::http::StatusCode::FORBIDDEN);
        assert!(saved.lock().unwrap().is_empty());
        let mut readonly = state;
        let mut config = (*readonly.config).clone();
        config.local_permission = Permission::ReadOnly;
        readonly.config = Arc::new(config);
        assert_eq!(
            put_profile(&readonly, LOCAL, "mine").await,
            axum::http::StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn a_profile_can_be_exported_as_toml() {
        let (state, _) = profile_state();
        let ok = profile_toml(State(state.clone()), axum::extract::Path("known".into())).await;
        assert_eq!(ok.status(), axum::http::StatusCode::OK);
        let body = axum::body::to_bytes(ok.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&body[..], b"name = \"Known\"\n");
        let missing = profile_toml(State(state), axum::extract::Path("nope".into())).await;
        assert_eq!(missing.status(), axum::http::StatusCode::NOT_FOUND);
    }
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
        follows_sandbox: AtomicBool::new(false),
    });
    if let Ok(mut c) = s.hub.clients.lock() {
        c.insert(id, handle.clone());
    }
    tracing::info!(client = id.0, %addr, ?permission, "client connected");

    let welcome = ServerMessage::Welcome {
        client: id,
        permission,
        protocol: PROTOCOL_VERSION,
        server: format!("klight-engine {}", crate::VERSION),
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
    // Devices this client is probing; each is released when it goes away.
    let mut probed: BTreeSet<String> = BTreeSet::new();
    // Buttons of the console this client pressed and has not released (a
    // flash held on a tablet that drops off the network), each with where its
    // press went: released there, by the client or when it leaves, as its
    // keys are.
    let mut pressed: BTreeMap<WidgetId, Destination> = BTreeMap::new();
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
                // A viewer following a sandbox sees it but never edits it
                // (SPEC §8.5); its commands would otherwise reach the live
                // while it shows the sandbox. The master controls still do.
                let follower = handle.follows_sandbox.load(Ordering::Relaxed)
                    && s.hooks
                        .sandbox
                        .as_ref()
                        .and_then(|c| c.owner_view())
                        .is_some_and(|(o, _)| o != id);
                if !permission.allows(&command) || (follower && !is_master_command(&command)) {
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
                let switching = match s.hub.show_switching.lock() {
                    Ok(switching) => switching,
                    Err(_) => {
                        s.hub.send(
                            &handle,
                            ServerMessage::Error {
                                seq: 0,
                                id: Some(cmd_id),
                                error: ApiError::Busy,
                            },
                        );
                        continue;
                    }
                };
                if *switching {
                    s.hub.send(
                        &handle,
                        ServerMessage::Error {
                            seq: 0,
                            id: Some(cmd_id),
                            error: ApiError::Busy,
                        },
                    );
                    continue;
                }
                let global = s.hub.next_cmd.fetch_add(1, Ordering::Relaxed) + 1;
                if let Ok(mut p) = s.hub.pending.lock() {
                    p.insert(
                        global,
                        PendingCommand::Client {
                            client: id,
                            id: cmd_id,
                        },
                    );
                }
                let held = match command {
                    Command::WidgetPress { id } => Some((id, true)),
                    Command::WidgetRelease { id } => Some((id, false)),
                    _ => None,
                };
                // A release goes where its press went: the client may have
                // opened or left a sandbox while holding the button.
                let dest = match held {
                    Some((widget, false)) => pressed.get(&widget).cloned(),
                    _ => None,
                }
                .unwrap_or_else(|| destination(&s, id, &command));
                let env = CommandEnvelope {
                    id: global,
                    source: source.clone(),
                    command,
                };
                let sent = send_command(&s, &dest, env);
                // Forgotten only once the engine has the release: one it
                // refused is sent again when the client leaves.
                match (held, &sent) {
                    (Some((widget, true)), Ok(Routed::Sent)) => {
                        pressed.insert(widget, dest);
                    }
                    (Some((widget, false)), Ok(_)) => {
                        pressed.remove(&widget);
                    }
                    _ => {}
                }
                let sent = match sent {
                    Ok(Routed::Sent) => Ok(()),
                    // Any other command was for a sandbox that closed as it
                    // was sent.
                    Ok(Routed::Gone) if !matches!(held, Some((_, false))) => {
                        Err(sandbox_error("no sandbox is open"))
                    }
                    // The sandbox it was pressed in is closed, and the button
                    // with it: nothing is left to release.
                    Ok(Routed::Gone) => {
                        if let Ok(mut p) = s.hub.pending.lock() {
                            p.remove(&global);
                        }
                        s.hub.send(
                            &handle,
                            ServerMessage::Ack {
                                seq: 0,
                                id: cmd_id,
                                warnings: Vec::new(),
                                show_seq: 0,
                            },
                        );
                        Ok(())
                    }
                    Err(e) => Err(e),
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
            Ok(ClientMessage::FollowSandbox { follow }) => {
                // The broadcast loop sends the new view in full: sent from
                // here, the snapshot could be followed by changes of the other
                // view, computed by the loop before this flag changed.
                handle.follows_sandbox.store(follow, Ordering::Relaxed);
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
            Ok(ClientMessage::ProfileProbe { id, device, probe }) => {
                let error = if permission != Permission::Full {
                    Some(ApiError::Forbidden)
                } else if probed.len() >= MAX_PROBED_DEVICES && !probed.contains(&device) {
                    Some(ApiError::Malformed {
                        reason: "too many devices are being probed".into(),
                    })
                } else {
                    match &s.hooks.probe {
                        Some(f) => match f(&device, probe) {
                            Ok(()) => {
                                probed.insert(device);
                                None
                            }
                            Err(reason) => Some(ApiError::Malformed { reason }),
                        },
                        None => Some(ApiError::Malformed {
                            reason: "this engine cannot test controller LEDs".into(),
                        }),
                    }
                };
                let reply = match error {
                    Some(error) => ServerMessage::Error {
                        seq: 0,
                        id: Some(id),
                        error,
                    },
                    None => ServerMessage::Ack {
                        seq: 0,
                        id,
                        warnings: Vec::new(),
                        show_seq: 0,
                    },
                };
                s.hub.send(&handle, reply);
            }
            Ok(ClientMessage::ProfileProbeEnd { device }) => {
                if probed.remove(&device) {
                    if let Some(f) = &s.hooks.probe_end {
                        f(&device);
                    }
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
                            p.insert(
                                global,
                                PendingCommand::Client {
                                    client: id,
                                    id: cmd_id,
                                },
                            );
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
    if let Some(f) = &s.hooks.probe_end {
        for device in &probed {
            f(device);
        }
    }
    if let Some(f) = &s.hooks.key_in {
        for (code, mods) in &held_keys {
            f(id, code, *mods, false);
        }
    }
    // The engine ignores the release of a button that does not act while
    // held: every button still pressed is released, the core tells them apart.
    for (widget, dest) in pressed {
        let env = CommandEnvelope {
            id: s.hub.next_cmd.fetch_add(1, Ordering::Relaxed) + 1,
            source: source.clone(),
            command: Command::WidgetRelease { id: widget },
        };
        if let Err(e) = send_command(&s, &dest, env) {
            tracing::warn!(
                client = id.0,
                widget = widget.0,
                "cannot release a held button: {e:?}"
            );
        }
    }
    unregister(&s, id);
    writer.abort();
    tracing::info!(client = id.0, "client disconnected");
}

/// Where a command of a client goes: the live, or the sandbox engine it works
/// in. The engine is held weakly, so that a closed sandbox is told from one
/// opened after it (the allocation stays while the `Weak` does: no address
/// is reused under it).
#[derive(Clone)]
enum Destination {
    Live,
    Sandbox(Weak<EngineShared>),
}

/// What became of a command sent to a [`Destination`].
enum Routed {
    Sent,
    /// Its sandbox is closed: the command was not sent anywhere.
    Gone,
}

/// Where a command of client `client` goes now: the owner of a sandbox works
/// in it (SPEC §8.5), except for the master controls, which always reach the
/// live (§13).
fn destination(s: &AppState, client: ClientId, command: &Command) -> Destination {
    if is_master_command(command) {
        return Destination::Live;
    }
    match s.hooks.sandbox.as_ref().and_then(|c| c.owner_view()) {
        Some((owner, shared)) if owner == client => Destination::Sandbox(Arc::downgrade(&shared)),
        _ => Destination::Live,
    }
}

/// Sends a command to `dest`. A sandbox is reached only while that same
/// sandbox engine is open, whoever works in it now.
fn send_command(
    s: &AppState,
    dest: &Destination,
    env: CommandEnvelope,
) -> Result<Routed, ApiError> {
    match dest {
        Destination::Live => s
            .commands
            .try_send(env)
            .map(|()| Routed::Sent)
            .map_err(|_| ApiError::Busy),
        Destination::Sandbox(engine) => {
            let open = s.hooks.sandbox.as_ref().filter(|c| {
                c.owner_view()
                    .is_some_and(|(_, shared)| std::ptr::eq(engine.as_ptr(), Arc::as_ptr(&shared)))
            });
            match open {
                Some(c) => c.submit(env).map(|()| Routed::Sent),
                None => Ok(Routed::Gone),
            }
        }
    }
}

/// The controls an operator must always reach on the live, also while working
/// in a sandbox (SPEC §8.5, §13): blackout, grand master and tempo. *Stop all*
/// of the owner of a sandbox acts on the sandbox.
fn is_master_command(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::SetBlackout { .. }
            | Command::ToggleBlackout
            | Command::SetGrandMaster { .. }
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
        p.retain(
            |_, pending| !matches!(pending, PendingCommand::Client { client, .. } if *client == id),
        );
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
    // The viewers that followed the sandbox at the last tick.
    let mut following: BTreeSet<ClientId> = BTreeSet::new();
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
        // Read once per tick: the snapshots and the changes below must agree
        // on who sees what, even if a viewer starts or stops following now.
        let follows: BTreeSet<ClientId> = clients
            .iter()
            .filter(|(_, h)| h.follows_sandbox.load(Ordering::Relaxed))
            .map(|(c, _)| *c)
            .collect();
        let sees_sandbox = |c: ClientId| {
            owner
                .as_ref()
                .is_some_and(|(o, _)| *o == c || follows.contains(&c))
        };
        // Whoever enters, leaves or gets a restarted sandbox, or starts or
        // stops following it, sees the other state in full at once (SPEC §8.5).
        let now_view = owner
            .as_ref()
            .map(|(c, shared)| (*c, Arc::as_ptr(shared) as usize));
        let mut changed: BTreeSet<ClientId> = BTreeSet::new();
        if now_view != view {
            changed.extend(
                [view.map(|v| v.0), now_view.map(|v| v.0)]
                    .into_iter()
                    .flatten(),
            );
            changed.extend(follows.union(&following).copied());
            sandbox = owner.as_ref().map(|(_, shared)| Feed::of(shared));
            view = now_view;
        } else if owner.is_some() {
            changed.extend(follows.symmetric_difference(&following).copied());
        }
        for c in changed {
            if let Some(h) = s.hub.client(c) {
                let shared = match &owner {
                    Some((_, sandbox)) if sees_sandbox(c) => sandbox,
                    _ => &s.shared,
                };
                s.hub.send(&h, snapshot_of(&s, shared));
            }
        }
        following = follows.clone();
        // Who sees the sandbox (its owner and the viewers following it) and
        // who sees the live.
        let (viewers, others): (Vec<_>, Vec<_>) =
            clients.iter().partition(|(c, _)| sees_sandbox(*c));
        let viewers: Vec<Arc<ClientHandle>> = viewers.into_iter().map(|(_, h)| h.clone()).collect();
        let others: Vec<Arc<ClientHandle>> = others.into_iter().map(|(_, h)| h.clone()).collect();
        live.send_changes(&s.hub, &s.shared, &others);
        if let (Some((_, shared)), Some(feed)) = (&owner, sandbox.as_mut()) {
            feed.send_changes(&s.hub, shared, &viewers);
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
            if let (Some((_, shared)), Some(feed)) = (&owner, sandbox.as_mut()) {
                feed.send_levels(&s.hub, shared, &viewers, refresh);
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
                    Some((c, sandbox)) if h.sees_sandbox_of(*client, *c) && !wants_live => sandbox,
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
