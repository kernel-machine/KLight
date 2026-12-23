//! The sandbox host (SPEC §8.5): runs the second engine on its own thread, at
//! a lower priority than the live tick, with its own panic handler. Its output
//! goes only to the visualizers (the API reads its `EngineShared`), never to
//! the output drivers.
//!
//! The live tick loop is not changed by it: it only copies the commands it has
//! accepted, when a sandbox asked to follow it (`klight_engine_core::TapRequest`).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use arc_swap::{ArcSwap, ArcSwapOption};
use crossbeam_channel::{Receiver, Sender, TrySendError};
use klight_api::{ApiError, SandboxControl, SandboxReadOnly, SandboxStatus};
use klight_engine_core::sandbox::{frozen, locked_widgets, Sandbox};
use klight_engine_core::{Clock, EngineShared, MirrorMsg, TapCopy, TapRequest};
use klight_model::{
    ClientId, Command, CommandEnvelope, CommandError, CommandResult, CommandSource, FunctionId,
    OperatingMode, SandboxItem, SandboxLog,
};

/// How long the live takes to answer a request to follow it: a few ticks.
const TAP_TIMEOUT: Duration = Duration::from_secs(2);
/// The sandbox log is saved at most this often.
const SAVE_EVERY: Duration = Duration::from_millis(250);
const QUEUE: usize = 4096;
/// A commit that has had no answer after this long is given up: the sandbox
/// is usable again instead of stuck "on its way" (the queue was full, or the
/// answer was dropped).
const COMMIT_TIMEOUT: Duration = Duration::from_secs(10);
/// The sandbox thread gives up after this many restarts in `RESTART_WINDOW`
/// (a deterministic panic, or a machine too loaded to follow the live).
const MAX_RESTARTS: usize = 5;
const RESTART_WINDOW: Duration = Duration::from_secs(60);
/// First wait before a restart; it doubles up to `MAX_BACKOFF`.
const FIRST_BACKOFF: Duration = Duration::from_millis(250);
const MAX_BACKOFF: Duration = Duration::from_secs(8);

/// What the owner sends to the sandbox thread.
enum Msg {
    User(Box<CommandEnvelope>),
    /// Everything sent before is applied; here is the log (for the commit).
    Flush(Sender<SandboxLog>),
}

/// The ways in and out of the input manager the host needs (learn in the
/// sandbox holds the control back from the live).
pub struct LearnPort {
    pub begin: Box<dyn Fn(ClientId) + Send + Sync>,
    pub end: Box<dyn Fn() + Send + Sync>,
}

struct Running {
    owner: ClientId,
    /// The engine of the sandbox; replaced when it restarts.
    shared: Arc<ArcSwap<EngineShared>>,
    tx: Sender<Msg>,
    /// Whether the thread still takes edits: see [`Worker::refuse_queued`].
    accepting: Arc<Mutex<bool>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    log: Arc<ArcSwap<SandboxLog>>,
    /// Since when the commit is in flight (`None`: it is not).
    committing: Option<Instant>,
    /// Why the sandbox thread gave up, if it did.
    failed: Arc<Mutex<Option<String>>>,
    /// Times the sandbox engine started again.
    restarts: Arc<AtomicU32>,
    /// What is read-only, kept until what it depends on changes.
    read_only: Mutex<Option<ReadOnlyCache>>,
    /// What the owner played, which no longer follows the live.
    detached: Arc<ArcSwap<Vec<SandboxItem>>>,
}

/// What [`SandboxReadOnly`] was worked out from.
struct ReadOnlyCache {
    live_seq: u64,
    sandbox_show_seq: u64,
    sandbox: usize,
    value: SandboxReadOnly,
}

/// The state is only ever held for a moment: whatever waits (the live
/// answering, a thread stopping) happens with it in one of the transitional
/// states, never with the lock.
enum State {
    Closed {
        /// A sandbox left open when the engine stopped, to offer.
        restore: Option<SandboxLog>,
        notice: Option<String>,
    },
    /// Being opened: the live is asked for a copy.
    Opening,
    /// Boxed: the running sandbox is much larger than the other states.
    Open(Box<Running>),
    /// Being closed: its thread is stopping.
    Closing,
}

/// What was on offer when a sandbox started to open.
struct Offer {
    restore: Option<SandboxLog>,
    notice: Option<String>,
}

/// Who works in the open sandbox, readable without the state lock: every
/// command of every client asks for it.
struct OwnerView {
    owner: ClientId,
    shared: Arc<ArcSwap<EngineShared>>,
}

pub struct SandboxHost {
    state: Mutex<State>,
    owner: ArcSwapOption<OwnerView>,
    /// The id of the commit in flight (0: none).
    commit_id: AtomicU64,
    /// The live still has to be told the sandbox is closed (its queue was
    /// full): tried again until it takes it.
    release_pending: AtomicBool,
    live: Arc<EngineShared>,
    live_commands: Sender<CommandEnvelope>,
    taps: Sender<TapRequest>,
    results: Sender<CommandResult>,
    clock: Arc<dyn Clock>,
    log_path: PathBuf,
    learn: LearnPort,
    me: Weak<SandboxHost>,
}

fn internal(command: Command) -> CommandEnvelope {
    CommandEnvelope {
        id: 0,
        source: CommandSource::Internal,
        command,
    }
}

fn refuse(reason: impl Into<String>) -> ApiError {
    ApiError::Sandbox {
        reason: reason.into(),
    }
}

/// The functions playing on the live, from what it publishes.
fn live_active(live: &EngineShared) -> Vec<FunctionId> {
    live.snapshot
        .load()
        .state
        .active
        .iter()
        .map(|a| a.id)
        .collect()
}

/// Asks the live for a copy of itself and the stream of what it accepts.
fn follow(taps: &Sender<TapRequest>) -> Result<(TapCopy, Receiver<MirrorMsg>), String> {
    // The live gives a copy only so often; one that was refused for that is
    // asked again once, a moment later.
    for attempt in 0..2 {
        let (reply, copy_rx) = crossbeam_channel::bounded(1);
        let (mirror, mirror_rx) = crossbeam_channel::bounded(QUEUE);
        taps.try_send(TapRequest { reply, mirror })
            .map_err(|_| "the live engine is busy".to_string())?;
        match copy_rx.recv_timeout(TAP_TIMEOUT) {
            Ok(copy) => return Ok((copy, mirror_rx)),
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) if attempt == 0 => {
                std::thread::sleep(Duration::from_millis(300));
            }
            Err(_) => break,
        }
    }
    Err("the live engine did not answer".to_string())
}

impl SandboxHost {
    pub fn new(
        live: Arc<EngineShared>,
        live_commands: Sender<CommandEnvelope>,
        taps: Sender<TapRequest>,
        results: Sender<CommandResult>,
        clock: Arc<dyn Clock>,
        log_path: PathBuf,
        learn: LearnPort,
    ) -> Arc<Self> {
        // A sandbox left open: offered to the user, not reopened by itself.
        let (restore, notice) = match klight_persist::load_sandbox_log(&log_path) {
            Ok(Some(log)) if !log.commands.is_empty() => (Some(log), None),
            Ok(_) => (None, None),
            Err(e) => {
                tracing::warn!("sandbox log dropped: {e}");
                klight_persist::remove_sandbox_log(&log_path);
                (
                    None,
                    Some(format!("the saved sandbox could not be read: {e}")),
                )
            }
        };
        Arc::new_cyclic(|me| Self {
            state: Mutex::new(State::Closed { restore, notice }),
            owner: ArcSwapOption::empty(),
            commit_id: AtomicU64::new(0),
            release_pending: AtomicBool::new(false),
            live,
            live_commands,
            taps,
            results,
            clock,
            log_path,
            learn,
            me: me.clone(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        // A poisoned lock only means a thread died holding it: the state is
        // still a valid one.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Tells the live the sandbox is closed, so it takes Design mode again.
    /// If its queue is full the telling is left for later.
    fn release_live(&self) -> bool {
        match self
            .live_commands
            .try_send(internal(Command::SetSandboxOpen { open: false }))
        {
            Ok(()) | Err(TrySendError::Disconnected(_)) => {
                self.release_pending.store(false, Ordering::SeqCst);
                true
            }
            Err(TrySendError::Full(_)) => {
                self.release_pending.store(true, Ordering::SeqCst);
                false
            }
        }
    }

    /// Takes the state `Opening` if nothing is open or going on: the caller
    /// then opens with no lock held. A pending release of the live goes first.
    /// Returns what was offered to restore, which `restoring` needs.
    fn begin_open(&self, restoring: bool) -> Result<Offer, ApiError> {
        let mut state = self.lock();
        match &*state {
            State::Closed { restore, .. } => {
                if restoring && restore.is_none() {
                    return Err(refuse("there is no saved sandbox"));
                }
            }
            State::Open(_) => return Err(refuse("a sandbox is already open")),
            State::Opening | State::Closing => return Err(refuse("a sandbox is busy")),
        }
        if self.release_pending.load(Ordering::SeqCst) && !self.release_live() {
            return Err(ApiError::Busy);
        }
        match std::mem::replace(&mut *state, State::Opening) {
            State::Closed { restore, notice } => Ok(Offer { restore, notice }),
            other => {
                *state = other;
                Err(refuse("a sandbox is busy"))
            }
        }
    }

    /// Opens a sandbox for `owner`, replaying `log` on the copy of the live.
    /// Called in the state `Opening`, with no lock held: it waits for the live.
    fn open(&self, owner: ClientId, log: SandboxLog) -> Result<Running, ApiError> {
        // The live stops accepting Design mode before it is copied.
        self.live_commands
            .try_send(internal(Command::SetSandboxOpen { open: true }))
            .map_err(|_| ApiError::Busy)?;
        let closed = |e: String| {
            self.release_live();
            refuse(e)
        };
        let (copy, mirror_rx) = follow(&self.taps).map_err(closed)?;
        if copy.state.mode != OperatingMode::Show {
            return Err(closed("switch the show to Show mode first".into()));
        }
        let mut sandbox =
            Sandbox::from_copy(copy.show, copy.config, &copy.state, &copy.rest, copy.now_us);
        if let Err((at, e)) = sandbox.replay(copy.now_us, &copy.state, &log) {
            klight_persist::remove_sandbox_log(&self.log_path);
            return Err(closed(format!(
                "the saved sandbox no longer fits the live and was dropped (edit {}: {e})",
                at + 1
            )));
        }
        let shared = Arc::new(ArcSwap::new(sandbox.engine().shared()));
        let (tx, rx) = crossbeam_channel::bounded(QUEUE);
        let stop = Arc::new(AtomicBool::new(false));
        let log_now = Arc::new(ArcSwap::from_pointee(sandbox.log()));
        let failed = Arc::new(Mutex::new(None));
        let restarts = Arc::new(AtomicU32::new(0));
        let detached = Arc::new(ArcSwap::from_pointee(Vec::new()));
        let accepting = Arc::new(Mutex::new(true));
        let worker = Worker {
            sandbox,
            mirror_rx,
            rx,
            accepting: accepting.clone(),
            shared: shared.clone(),
            log: log_now.clone(),
            stop: stop.clone(),
            live: self.live.clone(),
            taps: self.taps.clone(),
            results: self.results.clone(),
            clock: self.clock.clone(),
            log_path: self.log_path.clone(),
            saved: None,
            failed: failed.clone(),
            restarts: restarts.clone(),
            recent_restarts: Vec::new(),
            detached: detached.clone(),
        };
        let thread = std::thread::Builder::new()
            .name("klight-sandbox".into())
            .spawn(move || worker.run())
            .map_err(|e| closed(e.to_string()))?;
        Ok(Running {
            owner,
            shared,
            tx,
            accepting,
            stop,
            thread: Some(thread),
            log: log_now,
            committing: None,
            failed,
            restarts,
            read_only: Mutex::new(None),
            detached,
        })
    }

    /// `open` and the state that follows it, with no lock held while the live
    /// is waited for. `offer` is put back if it fails, unless it was the
    /// offer that was being restored.
    fn open_for(
        &self,
        owner: ClientId,
        log: SandboxLog,
        offer: Offer,
        restoring: bool,
    ) -> Result<(), ApiError> {
        let offered = restoring.then(|| log.clone());
        let r = self.open(owner, log);
        let mut state = self.lock();
        match r {
            Ok(running) => {
                self.owner.store(Some(Arc::new(OwnerView {
                    owner,
                    shared: running.shared.clone(),
                })));
                *state = State::Open(Box::new(running));
                Ok(())
            }
            Err(e) => {
                *state = if restoring {
                    // A log that no longer fits was dropped with its file;
                    // one that could not be opened now (the live busy or
                    // not in Show mode) stays on offer. The user is told why.
                    State::Closed {
                        restore: offered.filter(|_| self.log_path.exists()),
                        notice: match &e {
                            ApiError::Sandbox { reason } => Some(reason.clone()),
                            _ => None,
                        },
                    }
                } else {
                    State::Closed {
                        restore: offer.restore,
                        notice: offer.notice,
                    }
                };
                Err(e)
            }
        }
    }

    /// What the live plays, and what that freezes in the sandbox: the core
    /// works it out, only when the live or the sandbox changed.
    fn read_only(&self, r: &Running) -> SandboxReadOnly {
        let sandbox = r.shared.load_full();
        let key = (
            self.live.snapshot.load().seq,
            sandbox.show_seq.load(Ordering::Relaxed),
            Arc::as_ptr(&sandbox) as usize,
        );
        let mut cache = r.read_only.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = cache.as_ref() {
            if (c.live_seq, c.sandbox_show_seq, c.sandbox) == key {
                return c.value.clone();
            }
        }
        let frozen = frozen(&self.live.show.load(), &live_active(&self.live));
        let value = SandboxReadOnly {
            functions: frozen.functions.iter().copied().collect(),
            groups: frozen.groups.iter().copied().collect(),
            palettes: frozen.palettes.iter().copied().collect(),
            widgets: locked_widgets(&sandbox.show.load(), &frozen),
        };
        *cache = Some(ReadOnlyCache {
            live_seq: key.0,
            sandbox_show_seq: key.1,
            sandbox: key.2,
            value: value.clone(),
        });
        value
    }

    /// Takes the open sandbox out of the state, leaving `Closing`; the caller
    /// finishes with [`Self::finish_close`], with no lock held.
    fn begin_close(&self, state: &mut State) -> Option<Running> {
        match std::mem::replace(state, State::Closing) {
            State::Open(r) => {
                self.owner.store(None);
                Some(*r)
            }
            other => {
                *state = other;
                None
            }
        }
    }

    /// Stops the thread and lets the live go back to Design. `keep_log` keeps
    /// the saved edits to be offered again (the thread gave up).
    fn finish_close(&self, mut r: Running, keep_log: Option<String>) {
        r.stop.store(true, Ordering::SeqCst);
        if let Some(t) = r.thread.take() {
            let _ = t.join();
        }
        let restore = match &keep_log {
            Some(_) => klight_persist::load_sandbox_log(&self.log_path)
                .ok()
                .flatten()
                .filter(|l| !l.commands.is_empty()),
            None => {
                klight_persist::remove_sandbox_log(&self.log_path);
                None
            }
        };
        self.commit_id.store(0, Ordering::SeqCst);
        self.release_live();
        (self.learn.end)();
        *self.lock() = State::Closed {
            restore,
            notice: keep_log,
        };
    }

    /// Closes the sandbox on a thread of its own: for callers that must not
    /// wait (the results of the live are read by one thread).
    fn close_in_background(&self, keep_log: Option<String>) {
        let r = {
            let mut state = self.lock();
            match self.begin_close(&mut state) {
                Some(r) => r,
                None => return,
            }
        };
        match self.me.upgrade() {
            Some(host) => {
                let spawned = std::thread::Builder::new()
                    .name("klight-sandbox-close".into())
                    .spawn(move || host.finish_close(r, keep_log));
                if let Err(e) = spawned {
                    tracing::error!("cannot close the sandbox in the background: {e}");
                }
            }
            None => self.finish_close(r, keep_log),
        }
    }

    /// Gives up a commit that never got an answer.
    fn expire_commit(&self, r: &mut Running) {
        if r.committing.is_some_and(|at| at.elapsed() > COMMIT_TIMEOUT) {
            tracing::warn!("sandbox commit got no answer: given up");
            r.committing = None;
            self.commit_id.store(0, Ordering::SeqCst);
        }
    }
}

impl SandboxControl for SandboxHost {
    fn status(&self) -> SandboxStatus {
        let mut state = self.lock();
        // The live was not told yet that the sandbox is closed.
        if matches!(&*state, State::Closed { .. }) && self.release_pending.load(Ordering::SeqCst) {
            self.release_live();
        }
        // The sandbox thread gave up: close it, keeping the edits to offer.
        let failure = match &*state {
            State::Open(r) => r.failed.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            _ => None,
        };
        if let Some(why) = failure {
            drop(state);
            self.close_in_background(Some(format!(
                "the sandbox stopped ({why}); its edits were kept, reopen it to go on"
            )));
            return SandboxStatus::default();
        }
        match &mut *state {
            State::Closed { restore, notice } => SandboxStatus {
                restore: restore
                    .as_ref()
                    .map(|l| u32::try_from(l.commands.len()).unwrap_or(u32::MAX)),
                notice: notice.clone(),
                ..SandboxStatus::default()
            },
            State::Opening | State::Closing => SandboxStatus::default(),
            State::Open(r) => {
                self.expire_commit(r);
                SandboxStatus {
                    open: true,
                    read_only: self.read_only(r),
                    owner: Some(r.owner),
                    orphaned: false,
                    edits: u32::try_from(r.log.load().commands.len()).unwrap_or(u32::MAX),
                    committing: r.committing.is_some(),
                    restarts: r.restarts.load(Ordering::Relaxed),
                    restore: None,
                    notice: None,
                    detached: r.detached.load().as_ref().clone(),
                }
            }
        }
    }

    fn owner_view(&self) -> Option<(ClientId, Arc<EngineShared>)> {
        let view = self.owner.load();
        view.as_ref().map(|v| (v.owner, v.shared.load_full()))
    }

    fn enter(&self, client: ClientId, remote: bool, pin: Option<&str>) -> Result<(), ApiError> {
        if remote {
            if let Some(required) = &self.live.show.load().settings.design_pin {
                if pin != Some(required.as_str()) {
                    return Err(ApiError::Command {
                        error: CommandError::BadPin,
                    });
                }
            }
        }
        // A new sandbox replaces the one that was offered (its log file is
        // overwritten as soon as the new one is saved).
        let offer = self.begin_open(false)?;
        self.open_for(client, SandboxLog::default(), offer, false)
    }

    fn submit(&self, env: CommandEnvelope) -> Result<(), ApiError> {
        let (tx, accepting) = {
            let mut state = self.lock();
            let State::Open(r) = &mut *state else {
                return Err(refuse("no sandbox is open"));
            };
            self.expire_commit(r);
            if r.committing.is_some() {
                return Err(refuse("the commit is on its way"));
            }
            (r.tx.clone(), r.accepting.clone())
        };
        // Sent under the lock the thread takes before its last answers: an
        // edit is either answered by it or refused here, never left in a
        // queue nobody reads.
        let accepting = accepting.lock().unwrap_or_else(PoisonError::into_inner);
        if !*accepting {
            return Err(refuse("the sandbox is closing"));
        }
        tx.try_send(Msg::User(Box::new(env)))
            .map_err(|_| ApiError::Busy)
    }

    fn commit(&self, client: ClientId, id: u64) -> Result<CommandEnvelope, ApiError> {
        let tx = {
            let mut state = self.lock();
            let State::Open(r) = &mut *state else {
                return Err(refuse("no sandbox is open"));
            };
            if r.owner != client {
                return Err(ApiError::Forbidden);
            }
            self.expire_commit(r);
            if r.committing.is_some() {
                return Err(refuse("the commit is already on its way"));
            }
            // From here nothing more is accepted from the owner.
            r.committing = Some(Instant::now());
            self.commit_id.store(id, Ordering::SeqCst);
            r.tx.clone()
        };
        // What the owner sent before is part of the commit. The wait is with
        // no lock held.
        let (reply, rx) = crossbeam_channel::bounded(1);
        let log = tx
            .send_timeout(Msg::Flush(reply), TAP_TIMEOUT)
            .map_err(|_| ApiError::Busy)
            .and_then(|()| {
                rx.recv_timeout(TAP_TIMEOUT)
                    .map_err(|_| refuse("the sandbox did not answer"))
            });
        match log {
            Ok(log) => Ok(CommandEnvelope {
                id,
                source: CommandSource::Internal,
                command: Command::CommitSandbox {
                    commands: log.commands,
                },
            }),
            Err(e) => {
                self.abort_commit(client);
                Err(e)
            }
        }
    }

    fn abort_commit(&self, client: ClientId) {
        if let State::Open(r) = &mut *self.lock() {
            if r.owner == client {
                r.committing = None;
                self.commit_id.store(0, Ordering::SeqCst);
            }
        }
    }

    fn discard(&self, client: ClientId, orphaned: bool) -> Result<(), ApiError> {
        let r = {
            let mut state = self.lock();
            match &*state {
                State::Open(r) if r.owner == client || orphaned => {}
                State::Open(_) => return Err(ApiError::Forbidden),
                _ => return Err(refuse("no sandbox is open")),
            }
            self.begin_close(&mut state)
        };
        if let Some(r) = r {
            self.finish_close(r, None);
        }
        Ok(())
    }

    fn take_over(&self, client: ClientId, orphaned: bool) -> Result<(), ApiError> {
        match &mut *self.lock() {
            State::Open(r) if r.owner == client => Ok(()),
            State::Open(r) if orphaned => {
                // Whatever the old owner was learning is let go.
                (self.learn.end)();
                r.owner = client;
                self.owner.store(Some(Arc::new(OwnerView {
                    owner: client,
                    shared: r.shared.clone(),
                })));
                Ok(())
            }
            State::Open(_) => Err(refuse("its owner is still there")),
            _ => Err(refuse("no sandbox is open")),
        }
    }

    fn restore(&self, client: ClientId) -> Result<(), ApiError> {
        let mut offer = self.begin_open(true)?;
        let log = offer.restore.take().unwrap_or_default();
        self.open_for(client, log, offer, true)
    }

    fn dismiss_restore(&self) {
        if let State::Closed { restore, notice } = &mut *self.lock() {
            *restore = None;
            *notice = None;
            klight_persist::remove_sandbox_log(&self.log_path);
        }
    }

    fn result(&self, result: &CommandResult) {
        let id = self.commit_id.load(Ordering::SeqCst);
        if id == 0 || result.id != id {
            return;
        }
        match &result.result {
            // The live took the edits: the sandbox has done its work. The
            // thread that reads the results must not wait for it to stop.
            Ok(_) => self.close_in_background(None),
            Err(_) => {
                self.commit_id.store(0, Ordering::SeqCst);
                if let State::Open(r) = &mut *self.lock() {
                    r.committing = None;
                }
            }
        }
    }

    fn learn(&self, client: ClientId) {
        (self.learn.begin)(client);
    }

    fn learn_end(&self) {
        (self.learn.end)();
    }

    fn client_gone(&self, client: ClientId) {
        let mine = self
            .owner
            .load()
            .as_ref()
            .is_some_and(|v| v.owner == client);
        if mine {
            // Nobody is left to confirm the learn.
            (self.learn.end)();
        }
    }
}

impl Drop for SandboxHost {
    fn drop(&mut self) {
        // The engine stops with the sandbox still open: its log stays on disk
        // to be offered at the next start.
        if let State::Open(r) = &mut *self.lock() {
            r.stop.store(true, Ordering::SeqCst);
            if let Some(t) = r.thread.take() {
                let _ = t.join();
            }
        }
    }
}

/// The sandbox thread.
struct Worker {
    sandbox: Sandbox,
    mirror_rx: Receiver<MirrorMsg>,
    rx: Receiver<Msg>,
    /// Cleared, under its lock, before the last edits are answered.
    accepting: Arc<Mutex<bool>>,
    shared: Arc<ArcSwap<EngineShared>>,
    log: Arc<ArcSwap<SandboxLog>>,
    stop: Arc<AtomicBool>,
    live: Arc<EngineShared>,
    taps: Sender<TapRequest>,
    results: Sender<CommandResult>,
    clock: Arc<dyn Clock>,
    log_path: PathBuf,
    /// When the log was last saved, and what was saved.
    saved: Option<(std::time::Instant, SandboxLog)>,
    /// Why the thread gave up (read by the host).
    failed: Arc<Mutex<Option<String>>>,
    /// Restarts so far, for the status.
    restarts: Arc<AtomicU32>,
    /// When it restarted lately: too many in a short time is giving up.
    recent_restarts: Vec<Instant>,
    /// What the owner detached, as the status shows it.
    detached: Arc<ArcSwap<Vec<SandboxItem>>>,
}

/// What a pass of the sandbox thread found.
enum Pass {
    Ok,
    /// It fell behind the live, the live went away or it stopped following
    /// it: start again.
    Behind(String),
}

impl Worker {
    fn run(mut self) {
        raise_lower_priority();
        self.save(true);
        // Why the next pass must be a restart.
        let mut restart: Option<String> = None;
        while !self.stop.load(Ordering::Relaxed) {
            let started = std::time::Instant::now();
            // The whole body, the restart included: nothing here may kill
            // the thread (last line of defence).
            let outcome = catch_unwind(AssertUnwindSafe(|| match restart.take() {
                Some(why) => self.restart(&why),
                None => match self.pass() {
                    Pass::Ok => None,
                    Pass::Behind(why) => Some(why),
                },
            }));
            match outcome {
                Ok(next) => restart = next,
                Err(_) => {
                    tracing::error!("panic in the sandbox thread caught");
                    restart = Some("it panicked".into());
                }
            }
            if restart.is_some() && !self.backoff() {
                self.give_up("it keeps failing");
                self.refuse_queued();
                return;
            }
            let hz = u64::from(self.sandbox.engine().show().settings.tick_hz.clamp(1, 1000));
            let period = Duration::from_micros(1_000_000 / hz);
            if let Some(left) = period.checked_sub(started.elapsed()) {
                std::thread::sleep(left);
            }
        }
        // The last edits, made since the last save, are not lost when the
        // engine stops with the sandbox open.
        self.save(true);
        self.refuse_queued();
    }

    /// Answers the edits still queued as the thread ends (the sandbox was
    /// discarded or gave up before doing them): their senders wait for an
    /// answer, and the UI holds the edits it queued after them.
    fn refuse_queued(&self) {
        *self
            .accepting
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = false;
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::User(env) => {
                    let r = CommandResult {
                        id: env.id,
                        source: env.source,
                        result: Err(CommandError::SandboxUnavailable {
                            what: "an edit sent as it closed".into(),
                        }),
                    };
                    if let Err(TrySendError::Full(_)) = self.results.try_send(r) {
                        tracing::warn!("sandbox result dropped: consumer too slow");
                    }
                }
                Msg::Flush(reply) => self.answer_flush(&reply),
            }
        }
    }

    /// Sends the log to a commit waiting for it. Nobody waits any more when
    /// the commit timed out: that is no failure.
    fn answer_flush(&self, reply: &Sender<SandboxLog>) {
        if let Err(TrySendError::Full(_)) = reply.try_send(self.sandbox.log()) {
            tracing::warn!("sandbox log for a commit dropped: answered already");
        }
    }

    /// Notes a restart and works out how long to wait before it, longer each
    /// time. `None`: too many lately, give up.
    fn next_wait(&mut self, now: Instant) -> Option<Duration> {
        self.recent_restarts
            .retain(|at| now.duration_since(*at) < RESTART_WINDOW);
        if self.recent_restarts.len() >= MAX_RESTARTS {
            return None;
        }
        let n = u32::try_from(self.recent_restarts.len()).unwrap_or(u32::MAX);
        self.recent_restarts.push(now);
        self.restarts.fetch_add(1, Ordering::Relaxed);
        Some((FIRST_BACKOFF * 2u32.saturating_pow(n)).min(MAX_BACKOFF))
    }

    /// Waits before a restart. `false`: give up.
    fn backoff(&mut self) -> bool {
        let now = Instant::now();
        let Some(wait) = self.next_wait(now) else {
            return false;
        };
        // In slices, so that stopping is not kept waiting.
        let until = now + wait;
        while Instant::now() < until && !self.stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(25));
        }
        true
    }

    /// The thread ends: the host closes the sandbox, keeping its edits.
    fn give_up(&mut self, why: &str) {
        tracing::error!("sandbox gives up: {why}");
        self.save(true);
        *self.failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(why.to_string());
    }

    /// One tick: what the live did, what the user did, then the tick. It may
    /// be late (the live comes first): ticks are skipped, not caught up.
    fn pass(&mut self) -> Pass {
        let now = self.clock.now_us();
        let mut diverged = None;
        loop {
            match self.mirror_rx.try_recv() {
                Ok(m) => {
                    // The live took it and the sandbox did not: it no longer
                    // shows what the live does, so it starts again.
                    if let Err(e) = self.sandbox.mirror(m.now_us, &m.env) {
                        tracing::warn!("sandbox refused what the live accepted: {e}");
                        diverged = Some(format!("it diverged from the live ({e})"));
                    }
                }
                Err(crossbeam_channel::TryRecvError::Empty) => break,
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    return if self.stop.load(Ordering::Relaxed) {
                        Pass::Ok
                    } else {
                        Pass::Behind("it fell behind the live".into())
                    };
                }
            }
        }
        if let Some(why) = diverged {
            return Pass::Behind(why);
        }
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::User(env) => {
                    let live = self.live.snapshot.load_full();
                    let r = self.sandbox.apply(now, &live.state, *env);
                    // The log is up to date before the answer goes out.
                    if r_changed(&self.log, &self.sandbox) {
                        self.log.store(Arc::new(self.sandbox.log()));
                    }
                    self.publish_detached();
                    if let Err(TrySendError::Full(_)) = self.results.try_send(r) {
                        tracing::warn!("sandbox result dropped: consumer too slow");
                    }
                }
                Msg::Flush(reply) => self.answer_flush(&reply),
            }
        }
        self.sandbox.tick(now);
        self.save(false);
        Pass::Ok
    }

    /// Saves the log when it changed (and a moment has passed).
    fn save(&mut self, force: bool) {
        let log = self.log.load_full();
        let due = self
            .saved
            .as_ref()
            .is_none_or(|(at, saved)| *saved != *log && (force || at.elapsed() >= SAVE_EVERY));
        if !due {
            return;
        }
        match klight_persist::save_sandbox_log(&self.log_path, &log) {
            Ok(()) => self.saved = Some((std::time::Instant::now(), log.as_ref().clone())),
            Err(e) => {
                tracing::warn!("cannot save the sandbox log: {e}");
                self.saved = Some((std::time::Instant::now(), SandboxLog::default()));
            }
        }
    }

    /// A new copy of the live with the edits so far replayed on it. If the
    /// live cannot be followed now it returns why, to try again.
    fn restart(&mut self, why: &str) -> Option<String> {
        tracing::warn!("sandbox restarts: {why}");
        let log = self.log.load_full();
        let (copy, mirror_rx) = match follow(&self.taps) {
            Ok(x) => x,
            Err(e) => {
                tracing::error!("sandbox cannot restart: {e}");
                // The old engine goes on meanwhile.
                return Some(e);
            }
        };
        let mut sandbox =
            Sandbox::from_copy(copy.show, copy.config, &copy.state, &copy.rest, copy.now_us);
        // These edits were accepted already: what the live started since
        // does not drop them (the commit waits for it instead).
        if let Err((at, e)) = sandbox.replay_accepted(copy.now_us, &log) {
            // The edits no longer fit: what could be replayed stays.
            tracing::error!("sandbox log no longer applies at edit {}: {e}", at + 1);
        }
        self.log.store(Arc::new(sandbox.log()));
        self.shared.store(sandbox.engine().shared());
        self.sandbox = sandbox;
        self.mirror_rx = mirror_rx;
        // A new copy runs as the live does: nothing is detached.
        self.publish_detached();
        None
    }

    /// Publishes what is detached, when it changed.
    fn publish_detached(&mut self) {
        let now = self.sandbox.detached().items();
        if **self.detached.load() != now {
            self.detached.store(Arc::new(now));
        }
    }
}

/// Whether the log held by the host differs from the sandbox's (an undo or a
/// redo changes the log without changing its length by itself).
fn r_changed(held: &ArcSwap<SandboxLog>, sandbox: &Sandbox) -> bool {
    *held.load_full() != sandbox.log()
}

/// The sandbox yields to the live tick (SPEC §8.5).
fn raise_lower_priority() {
    if let Err(e) =
        thread_priority::set_current_thread_priority(thread_priority::ThreadPriority::Min)
    {
        tracing::warn!("cannot lower the sandbox thread priority ({e:?})");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use klight_engine_core::{Engine, EngineConfig, LoopHooks, MonotonicClock, TickLoop};
    use klight_model::{Function, Show};
    use klight_sim::scenario::{explicit, fixture, intensity, scene, test_show, DIM1};

    const OWNER: ClientId = ClientId(1);

    struct Rig {
        host: Arc<SandboxHost>,
        live: Arc<EngineShared>,
        commands: Sender<CommandEnvelope>,
        results: Receiver<CommandResult>,
        sandbox_results: Receiver<CommandResult>,
        learned: Arc<Mutex<Vec<&'static str>>>,
        _tick: TickLoop,
        dir: tempfile::TempDir,
    }

    fn rig_in(dir: tempfile::TempDir, mode: OperatingMode) -> Rig {
        let clock: Arc<dyn Clock> = Arc::new(MonotonicClock::new());
        let engine = Engine::new(test_show(), EngineConfig::default());
        let live = engine.shared();
        let (commands, cmd_rx) = crossbeam_channel::bounded(256);
        let (res_tx, results) = crossbeam_channel::bounded(256);
        let (sb_tx, sandbox_results) = crossbeam_channel::bounded(256);
        let (tap_tx, tap_rx) = crossbeam_channel::bounded(4);
        let hooks = LoopHooks {
            tap: Some(tap_rx),
            ..LoopHooks::default()
        };
        let tick = TickLoop::spawn(engine, clock.clone(), cmd_rx, res_tx, hooks).unwrap();
        let learned: Arc<Mutex<Vec<&'static str>>> = Arc::default();
        let host = SandboxHost::new(
            live.clone(),
            commands.clone(),
            tap_tx,
            sb_tx,
            clock,
            klight_persist::sandbox_path(&dir.path().join("show.klight")),
            LearnPort {
                begin: {
                    let l = learned.clone();
                    Box::new(move |_| l.lock().unwrap().push("begin"))
                },
                end: {
                    let l = learned.clone();
                    Box::new(move || l.lock().unwrap().push("end"))
                },
            },
        );
        let rig = Rig {
            host,
            live,
            commands,
            results,
            sandbox_results,
            learned,
            _tick: tick,
            dir,
        };
        rig.live_command(Command::SetMode { mode, pin: None });
        rig
    }

    fn rig() -> Rig {
        rig_in(tempfile::tempdir().unwrap(), OperatingMode::Show)
    }

    impl Rig {
        fn live_command(&self, command: Command) -> CommandResult {
            self.commands
                .send(CommandEnvelope {
                    id: 500,
                    source: CommandSource::Internal,
                    command,
                })
                .unwrap();
            self.result_of(500)
        }

        /// The result of command `id` (the host's own commands answer too).
        fn result_of(&self, id: u64) -> CommandResult {
            loop {
                let r = self.results.recv_timeout(Duration::from_secs(2)).unwrap();
                if r.id == id {
                    return r;
                }
            }
        }

        fn user(&self, id: u64, command: Command) -> CommandResult {
            self.host
                .submit(CommandEnvelope {
                    id,
                    source: CommandSource::LocalUi,
                    command,
                })
                .unwrap();
            self.sandbox_results
                .recv_timeout(Duration::from_secs(2))
                .unwrap()
        }

        fn sandbox_show(&self) -> Arc<Show> {
            self.host.owner_view().unwrap().1.show.load_full()
        }
    }

    fn new_scene(id: u32) -> Command {
        Command::SetFunction {
            function: scene(id, vec![explicit(fixture(DIM1), intensity(1.0))], 0),
        }
    }

    fn named(show: &Show, id: u32) -> Option<Function> {
        show.function(FunctionId(id)).cloned()
    }

    #[test]
    fn a_sandbox_needs_the_show_mode_and_the_pin_and_is_one_at_a_time() {
        let design = rig_in(tempfile::tempdir().unwrap(), OperatingMode::Design);
        let e = design.host.enter(OWNER, false, None).unwrap_err();
        assert!(matches!(e, ApiError::Sandbox { .. }), "{e:?}");
        assert!(!design.host.status().open);
        // The live never kept the lock on Design mode.
        design.live_command(Command::SetMode {
            mode: OperatingMode::Design,
            pin: None,
        });

        let r = rig();
        r.host.enter(OWNER, false, None).unwrap();
        assert!(r.host.status().open);
        assert_eq!(r.host.status().owner, Some(OWNER));
        assert!(matches!(
            r.host.enter(ClientId(2), false, None),
            Err(ApiError::Sandbox { .. })
        ));
        // While it is open the live refuses Design mode.
        let refused = r.live_command(Command::SetMode {
            mode: OperatingMode::Design,
            pin: None,
        });
        assert_eq!(refused.result.unwrap_err(), CommandError::SandboxOpen);
    }

    #[test]
    fn what_the_live_plays_is_published_as_read_only() {
        let r = rig();
        r.live_command(Command::SetMode {
            mode: OperatingMode::Design,
            pin: None,
        });
        r.live_command(new_scene(5));
        r.live_command(new_scene(6));
        r.live_command(Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        });
        r.live_command(Command::StartFunction { id: FunctionId(5) });
        r.host.enter(OWNER, false, None).unwrap();
        // Wait for the live to publish what it plays.
        let mut read_only = SandboxReadOnly::default();
        for _ in 0..40 {
            read_only = r.host.status().read_only;
            if !read_only.functions.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(read_only.functions, vec![FunctionId(5)]);
        assert!(read_only.widgets.is_empty());
    }

    #[test]
    fn the_pin_is_asked_of_remote_clients_only() {
        let r = rig();
        let mut show = test_show();
        show.settings.design_pin = Some("1234".into());
        r.live_command(Command::SetMode {
            mode: OperatingMode::Design,
            pin: None,
        });
        r.live_command(Command::LoadShow {
            show: Box::new(show),
        });
        r.live_command(Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        });
        let bad = r.host.enter(OWNER, true, Some("0000")).unwrap_err();
        assert!(matches!(
            bad,
            ApiError::Command {
                error: CommandError::BadPin
            }
        ));
        assert!(!r.host.status().open);
        r.host.enter(OWNER, true, Some("1234")).unwrap();
        r.host.discard(OWNER, false).unwrap();
        r.host.enter(OWNER, false, None).unwrap();
    }

    #[test]
    fn the_owner_edits_the_sandbox_and_the_commit_hands_it_over_as_the_live() {
        let r = rig();
        r.host.enter(OWNER, false, None).unwrap();
        let ok = r.user(1, new_scene(10));
        assert!(ok.result.is_ok(), "{ok:?}");
        assert!(named(&r.sandbox_show(), 10).is_some());
        assert!(named(&r.live.show.load(), 10).is_none(), "not on the live");
        assert_eq!(r.host.status().edits, 1);
        // What is saved to reopen it.
        let log = klight_persist::load_sandbox_log(&klight_persist::sandbox_path(
            &r.dir.path().join("show.klight"),
        ));
        for _ in 0..40 {
            if log.as_ref().is_ok_and(Option::is_some) {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }

        // The commit goes through the live like any command.
        let env = r.host.commit(OWNER, 900).unwrap();
        assert!(matches!(
            r.host.submit(CommandEnvelope {
                id: 2,
                source: CommandSource::LocalUi,
                command: new_scene(11)
            }),
            Err(ApiError::Sandbox { .. })
        ));
        r.commands.send(env).unwrap();
        let result = r.result_of(900);
        assert!(result.result.is_ok(), "{result:?}");
        r.host.result(&result);
        assert!(named(&r.live.show.load(), 10).is_some());
        // It closes on a thread of its own: the one that reads the results
        // of the live must not wait for it.
        for _ in 0..80 {
            let gone = klight_persist::load_sandbox_log(&klight_persist::sandbox_path(
                &r.dir.path().join("show.klight"),
            ))
            .is_ok_and(|l| l.is_none());
            if !r.host.status().open && r.host.owner_view().is_none() && gone {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(!r.host.status().open);
        assert!(
            klight_persist::load_sandbox_log(&klight_persist::sandbox_path(
                &r.dir.path().join("show.klight")
            ))
            .unwrap()
            .is_none(),
            "the log goes with the sandbox"
        );
        // And the live can be edited again.
        let r2 = r.live_command(Command::SetMode {
            mode: OperatingMode::Design,
            pin: None,
        });
        assert!(r2.result.is_ok());
    }

    #[test]
    fn a_refused_commit_leaves_the_sandbox_open() {
        let r = rig();
        r.live_command(Command::SetMode {
            mode: OperatingMode::Design,
            pin: None,
        });
        r.live_command(new_scene(5));
        r.live_command(Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        });
        r.host.enter(OWNER, false, None).unwrap();
        let mut edited = named(&r.sandbox_show(), 5).unwrap();
        edited.name = "edited".into();
        assert!(r
            .user(1, Command::SetFunction { function: edited })
            .result
            .is_ok());
        // The live starts it meanwhile: the commit has to wait.
        r.live_command(Command::StartFunction { id: FunctionId(5) });
        let env = r.host.commit(OWNER, 901).unwrap();
        r.commands.send(env).unwrap();
        let result = r.result_of(901);
        assert!(matches!(
            result.result,
            Err(CommandError::SandboxBlocked { .. })
        ));
        r.host.result(&result);
        assert!(r.host.status().open, "the work is not lost");
        assert!(!r.host.status().committing);
        // And it can be committed once the function stops.
        r.live_command(Command::StopFunction { id: FunctionId(5) });
        std::thread::sleep(Duration::from_millis(100));
        let env = r.host.commit(OWNER, 902).unwrap();
        r.commands.send(env).unwrap();
        let result = r.result_of(902);
        assert!(result.result.is_ok(), "{result:?}");
        r.host.result(&result);
        assert_eq!(named(&r.live.show.load(), 5).unwrap().name, "edited");
    }

    #[test]
    fn discarding_closes_it_and_only_the_owner_or_anyone_if_it_went_away() {
        let r = rig();
        r.host.enter(OWNER, false, None).unwrap();
        assert!(matches!(
            r.host.discard(ClientId(2), false),
            Err(ApiError::Forbidden)
        ));
        r.host.discard(ClientId(2), true).unwrap();
        assert!(!r.host.status().open);
        assert!(r.host.owner_view().is_none());
        // The live is free again, and what the sandbox did never reached it.
        let ok = r.live_command(Command::SetMode {
            mode: OperatingMode::Design,
            pin: None,
        });
        assert!(ok.result.is_ok());
    }

    /// Every edit sent to the sandbox is answered, even when it closes before
    /// doing it: the UI waits for the answer, and the edits it queued after.
    #[test]
    fn edits_still_queued_when_the_sandbox_closes_are_answered() {
        let r = rig();
        r.host.enter(OWNER, false, None).unwrap();
        for id in 1..=20 {
            r.host
                .submit(CommandEnvelope {
                    id,
                    source: CommandSource::LocalUi,
                    command: new_scene(100 + u32::try_from(id).unwrap()),
                })
                .unwrap();
        }
        r.host.discard(OWNER, false).unwrap();
        let mut answered = std::collections::BTreeSet::new();
        while let Ok(res) = r.sandbox_results.recv_timeout(Duration::from_secs(2)) {
            answered.insert(res.id);
        }
        assert_eq!(answered, (1..=20).collect());
    }

    /// The thread answers what is queued as it ends, but its queue lives on
    /// until the thread is gone (and while the host has not seen it give up,
    /// the sandbox is still open): an edit sent then is refused, never taken
    /// and left unanswered.
    #[test]
    fn an_edit_sent_after_the_last_answers_is_refused_not_lost() {
        let r = rig();
        r.host.enter(OWNER, false, None).unwrap();
        let (tx, rx) = crossbeam_channel::bounded(QUEUE);
        let (results, answers) = crossbeam_channel::bounded(QUEUE);
        let worker = {
            let mut guard = r.host.lock();
            let State::Open(running) = &mut *guard else {
                panic!("closed")
            };
            running.tx = tx;
            let mut worker = worker_of(&r, running);
            worker.rx = rx;
            worker.results = results;
            worker
        };
        worker.refuse_queued();
        let sent = r.host.submit(CommandEnvelope {
            id: 1,
            source: CommandSource::LocalUi,
            command: new_scene(100),
        });
        // Nothing reads the queue any more.
        if sent.is_ok() {
            assert!(answers.try_recv().is_ok(), "accepted and never answered");
        }
        drop(worker);
    }

    #[test]
    fn a_sandbox_whose_owner_went_away_can_be_taken_over() {
        let r = rig();
        r.host.enter(OWNER, false, None).unwrap();
        assert!(r.user(1, new_scene(10)).result.is_ok());
        let other = ClientId(2);
        // Not while its owner is there.
        assert!(matches!(
            r.host.take_over(other, false),
            Err(ApiError::Sandbox { .. })
        ));
        assert_eq!(r.host.status().owner, Some(OWNER));
        r.host.take_over(other, true).unwrap();
        assert_eq!(r.host.status().owner, Some(other));
        assert_eq!(r.host.owner_view().unwrap().0, other);
        // The work is still there, and only the new owner can discard it.
        assert!(named(&r.sandbox_show(), 10).is_some());
        assert!(matches!(
            r.host.discard(OWNER, false),
            Err(ApiError::Forbidden)
        ));
        r.host.discard(other, false).unwrap();
    }

    #[test]
    fn learn_holds_the_control_until_the_owner_ends_it_or_goes_away() {
        let r = rig();
        r.host.enter(OWNER, false, None).unwrap();
        r.host.learn(OWNER);
        r.host.learn_end();
        r.host.learn(OWNER);
        r.host.client_gone(ClientId(9));
        r.host.client_gone(OWNER);
        r.host.learn(OWNER);
        r.host.discard(OWNER, false).unwrap();
        assert_eq!(
            *r.learned.lock().unwrap(),
            vec!["begin", "end", "begin", "end", "begin", "end"]
        );
    }

    #[test]
    fn a_saved_log_is_offered_and_reopens_the_sandbox_or_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let path = klight_persist::sandbox_path(&dir.path().join("show.klight"));
        let log = SandboxLog {
            commands: vec![new_scene(10), new_scene(11)],
        };
        klight_persist::save_sandbox_log(&path, &log).unwrap();
        let r = rig_in(dir, OperatingMode::Show);
        assert_eq!(r.host.status().restore, Some(2));
        assert!(!r.host.status().open);
        r.host.restore(OWNER).unwrap();
        assert!(named(&r.sandbox_show(), 10).is_some());
        assert!(named(&r.sandbox_show(), 11).is_some());
        assert_eq!(r.host.status().restore, None);
        assert_eq!(r.host.status().edits, 2);
        r.host.discard(OWNER, false).unwrap();

        // A log that no longer fits the live is dropped with a message.
        let dir = tempfile::tempdir().unwrap();
        let path = klight_persist::sandbox_path(&dir.path().join("show.klight"));
        let stale = SandboxLog {
            commands: vec![Command::RemoveFunction {
                id: FunctionId(404),
            }],
        };
        klight_persist::save_sandbox_log(&path, &stale).unwrap();
        let r = rig_in(dir, OperatingMode::Show);
        assert_eq!(r.host.status().restore, Some(1));
        let err = r.host.restore(OWNER).unwrap_err();
        assert!(matches!(err, ApiError::Sandbox { .. }), "{err:?}");
        let status = r.host.status();
        assert!(!status.open);
        assert_eq!(status.restore, None);
        assert!(status.notice.is_some());
        assert!(klight_persist::load_sandbox_log(&path).unwrap().is_none());
        // The live is not left locked.
        assert!(r
            .live_command(Command::SetMode {
                mode: OperatingMode::Design,
                pin: None
            })
            .result
            .is_ok());
    }

    #[test]
    fn a_saved_log_that_cannot_be_reopened_now_stays_on_offer() {
        let dir = tempfile::tempdir().unwrap();
        let path = klight_persist::sandbox_path(&dir.path().join("show.klight"));
        let log = SandboxLog {
            commands: vec![new_scene(10)],
        };
        klight_persist::save_sandbox_log(&path, &log).unwrap();
        // The live is in Design mode: the sandbox cannot open yet.
        let r = rig_in(dir, OperatingMode::Design);
        assert!(r.host.restore(OWNER).is_err());
        let status = r.host.status();
        assert!(!status.open);
        assert_eq!(status.restore, Some(1));
        assert!(status.notice.is_some());
    }

    #[test]
    fn a_damaged_log_is_not_offered() {
        let dir = tempfile::tempdir().unwrap();
        let path = klight_persist::sandbox_path(&dir.path().join("show.klight"));
        std::fs::write(&path, b"{ not json").unwrap();
        let r = rig_in(dir, OperatingMode::Show);
        let status = r.host.status();
        assert_eq!(status.restore, None);
        assert!(status.notice.is_some());
    }

    /// A worker on its own, as the host would start it.
    fn worker_of(r: &Rig, running: &Running) -> Worker {
        Worker {
            sandbox: Sandbox::from_copy(
                r.live.show.load_full(),
                EngineConfig::default(),
                &Default::default(),
                &[],
                0,
            ),
            mirror_rx: crossbeam_channel::bounded(1).1,
            rx: crossbeam_channel::bounded(1).1,
            accepting: running.accepting.clone(),
            shared: running.shared.clone(),
            log: running.log.clone(),
            stop: Arc::new(AtomicBool::new(false)),
            live: r.live.clone(),
            taps: r.host.taps.clone(),
            results: crossbeam_channel::bounded(1).0,
            clock: r.host.clock.clone(),
            log_path: r.host.log_path.clone(),
            saved: None,
            failed: Arc::default(),
            restarts: Arc::default(),
            recent_restarts: Vec::new(),
            detached: running.detached.clone(),
        }
    }

    #[test]
    fn the_sandbox_starts_again_from_a_new_copy_and_its_log() {
        let r = rig();
        r.host.enter(OWNER, false, None).unwrap();
        assert!(r.user(1, new_scene(10)).result.is_ok());
        let first = r.host.owner_view().unwrap().1;
        // The thread restarts the way it does after a panic: the stream from
        // the live is dropped and the edits are replayed on a new copy.
        let guard = r.host.lock();
        let State::Open(running) = &*guard else {
            panic!("closed")
        };
        let mut worker = worker_of(&r, running);
        assert_eq!(worker.restart("test"), None);
        assert!(named(worker.sandbox.engine().show(), 10).is_some());
        assert!(!Arc::ptr_eq(&first, &running.shared.load_full()));
        // And it follows the live again.
        r.live_command(Command::SetBlackout { on: true });
        std::thread::sleep(Duration::from_millis(80));
        let m = worker
            .mirror_rx
            .recv_timeout(Duration::from_secs(1))
            .unwrap();
        assert!(matches!(m.env.command, Command::SetBlackout { on: true }));
    }

    #[test]
    fn a_commit_that_gets_no_answer_does_not_leave_the_sandbox_stuck() {
        let r = rig();
        r.host.enter(OWNER, false, None).unwrap();
        r.host.commit(OWNER, 900).unwrap();
        assert!(r.host.status().committing);
        assert!(matches!(
            r.host.submit(CommandEnvelope {
                id: 1,
                source: CommandSource::LocalUi,
                command: new_scene(10)
            }),
            Err(ApiError::Sandbox { .. })
        ));
        // The live queue was full: the API takes the commit back.
        r.host.abort_commit(OWNER);
        assert!(!r.host.status().committing);
        assert!(r.user(2, new_scene(10)).result.is_ok());
        // And it can be committed again.
        r.host.commit(OWNER, 901).unwrap();
    }

    #[test]
    fn the_owner_is_known_while_the_state_is_busy() {
        let r = rig();
        r.host.enter(OWNER, false, None).unwrap();
        // Whatever holds the state lock (a client waiting for the live), the
        // commands of everyone else only ask who the owner is.
        let _held = r.host.lock();
        assert_eq!(r.host.owner_view().unwrap().0, OWNER);
    }

    #[test]
    fn the_live_gives_copies_only_so_often() {
        let r = rig();
        let ask = || {
            let (reply, copy_rx) = crossbeam_channel::bounded(1);
            let (mirror, _mirror_rx) = crossbeam_channel::bounded(1);
            r.host.taps.send(TapRequest { reply, mirror }).unwrap();
            copy_rx.recv_timeout(Duration::from_secs(1))
        };
        assert!(ask().is_ok());
        assert!(ask().is_err(), "a second copy at once is refused");
        std::thread::sleep(Duration::from_millis(300));
        assert!(ask().is_ok());
    }

    #[test]
    fn the_sandbox_thread_waits_longer_each_time_and_then_gives_up() {
        let r = rig();
        r.host.enter(OWNER, false, None).unwrap();
        let guard = r.host.lock();
        let State::Open(running) = &*guard else {
            panic!("closed")
        };
        let mut worker = worker_of(&r, running);
        let t0 = Instant::now();
        let waits: Vec<Option<Duration>> =
            (0..=MAX_RESTARTS).map(|_| worker.next_wait(t0)).collect();
        assert_eq!(waits[0], Some(FIRST_BACKOFF));
        assert_eq!(waits[1], Some(FIRST_BACKOFF * 2));
        assert!(waits[2] > waits[1] && waits[3] > waits[2]);
        assert_eq!(waits[MAX_RESTARTS], None, "too many in a short time");
        // A calm minute later it may try again.
        assert!(worker.next_wait(t0 + RESTART_WINDOW).is_some());
    }

    #[test]
    fn a_sandbox_thread_that_gave_up_closes_and_offers_its_edits() {
        let r = rig();
        r.host.enter(OWNER, false, None).unwrap();
        assert!(r.user(1, new_scene(10)).result.is_ok());
        for _ in 0..40 {
            if klight_persist::load_sandbox_log(&r.host.log_path)
                .ok()
                .flatten()
                .is_some_and(|l| !l.commands.is_empty())
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        {
            let guard = r.host.lock();
            let State::Open(running) = &*guard else {
                panic!("closed")
            };
            *running.failed.lock().unwrap() = Some("it keeps failing".into());
        }
        // The status closes it, off the caller's thread.
        for _ in 0..80 {
            r.host.status();
            if r.host.status().restore.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let status = r.host.status();
        assert!(!status.open);
        assert_eq!(status.restore, Some(1), "{status:?}");
        assert!(status.notice.is_some());
        // The live is free again.
        assert!(r
            .live_command(Command::SetMode {
                mode: OperatingMode::Design,
                pin: None
            })
            .result
            .is_ok());
    }
}
