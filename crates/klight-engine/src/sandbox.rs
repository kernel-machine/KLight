//! The sandbox host (SPEC §8.5): runs the second engine on its own thread, at
//! a lower priority than the live tick, with its own panic handler. Its output
//! goes only to the visualizers (the API reads its `EngineShared`), never to
//! the output drivers.
//!
//! The live tick loop is not changed by it: it only copies the commands it has
//! accepted, when a sandbox asked to follow it (`klight_engine_core::TapRequest`).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use arc_swap::ArcSwap;
use crossbeam_channel::{Receiver, Sender, TrySendError};
use klight_api::{ApiError, SandboxControl, SandboxReadOnly, SandboxStatus};
use klight_engine_core::sandbox::{disabled_widgets, frozen, Sandbox};
use klight_engine_core::{Clock, EngineShared, MirrorMsg, TapCopy, TapRequest};
use klight_model::{
    ClientId, Command, CommandEnvelope, CommandError, CommandResult, CommandSource, FunctionId,
    OperatingMode, SandboxLog,
};

/// How long the live takes to answer a request to follow it: a few ticks.
const TAP_TIMEOUT: Duration = Duration::from_secs(2);
/// The sandbox log is saved at most this often.
const SAVE_EVERY: Duration = Duration::from_millis(250);
const QUEUE: usize = 4096;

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
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    log: Arc<ArcSwap<SandboxLog>>,
    committing: bool,
    /// What is read-only, kept until what it depends on changes.
    read_only: Mutex<Option<ReadOnlyCache>>,
}

/// What [`SandboxReadOnly`] was worked out from.
struct ReadOnlyCache {
    live_seq: u64,
    sandbox_show_seq: u64,
    sandbox: usize,
    value: SandboxReadOnly,
}

enum State {
    Closed {
        /// A sandbox left open when the engine stopped, to offer.
        restore: Option<SandboxLog>,
        notice: Option<String>,
    },
    Open(Running),
}

pub struct SandboxHost {
    state: Mutex<State>,
    /// The id of the commit in flight (0: none).
    commit_id: AtomicU64,
    live: Arc<EngineShared>,
    live_commands: Sender<CommandEnvelope>,
    taps: Sender<TapRequest>,
    results: Sender<CommandResult>,
    clock: Arc<dyn Clock>,
    log_path: PathBuf,
    learn: LearnPort,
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
    let (reply, copy_rx) = crossbeam_channel::bounded(1);
    let (mirror, mirror_rx) = crossbeam_channel::bounded(QUEUE);
    taps.try_send(TapRequest { reply, mirror })
        .map_err(|_| "the live engine is busy".to_string())?;
    let copy = copy_rx
        .recv_timeout(TAP_TIMEOUT)
        .map_err(|_| "the live engine did not answer".to_string())?;
    Ok((copy, mirror_rx))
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
        Arc::new(Self {
            state: Mutex::new(State::Closed { restore, notice }),
            commit_id: AtomicU64::new(0),
            live,
            live_commands,
            taps,
            results,
            clock,
            log_path,
            learn,
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        // A poisoned lock only means a thread died holding it: the state is
        // still a valid one.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Opens a sandbox for `owner`, replaying `log` on the copy of the live.
    fn open(&self, state: &mut State, owner: ClientId, log: SandboxLog) -> Result<(), ApiError> {
        // The live stops accepting Design mode before it is copied.
        self.live_commands
            .try_send(internal(Command::SetSandboxOpen { open: true }))
            .map_err(|_| ApiError::Busy)?;
        let closed = |e: String| {
            let _ = self
                .live_commands
                .try_send(internal(Command::SetSandboxOpen { open: false }));
            refuse(e)
        };
        let (copy, mirror_rx) = follow(&self.taps).map_err(closed)?;
        if copy.state.mode != OperatingMode::Show {
            return Err(closed("switch the show to Show mode first".into()));
        }
        let mut sandbox = Sandbox::from_copy(copy.show, copy.config, &copy.state, copy.now_us);
        let active: Vec<FunctionId> = copy.state.active.iter().map(|a| a.id).collect();
        if let Err((at, e)) = sandbox.replay(copy.now_us, &active, &log) {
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
        let worker = Worker {
            sandbox,
            mirror_rx,
            rx,
            shared: shared.clone(),
            log: log_now.clone(),
            stop: stop.clone(),
            live: self.live.clone(),
            taps: self.taps.clone(),
            results: self.results.clone(),
            clock: self.clock.clone(),
            log_path: self.log_path.clone(),
            saved: None,
        };
        let thread = std::thread::Builder::new()
            .name("klight-sandbox".into())
            .spawn(move || worker.run())
            .map_err(|e| closed(e.to_string()))?;
        *state = State::Open(Running {
            owner,
            shared,
            tx,
            stop,
            thread: Some(thread),
            log: log_now,
            committing: false,
            read_only: Mutex::new(None),
        });
        Ok(())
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
            widgets: disabled_widgets(&sandbox.show.load(), &frozen),
        };
        *cache = Some(ReadOnlyCache {
            live_seq: key.0,
            sandbox_show_seq: key.1,
            sandbox: key.2,
            value: value.clone(),
        });
        value
    }

    /// Closes the sandbox; the live goes back to being editable.
    fn close(&self, state: &mut State) {
        let State::Open(r) = std::mem::replace(
            state,
            State::Closed {
                restore: None,
                notice: None,
            },
        ) else {
            return;
        };
        r.stop.store(true, Ordering::SeqCst);
        if let Some(t) = r.thread {
            let _ = t.join();
        }
        klight_persist::remove_sandbox_log(&self.log_path);
        self.commit_id.store(0, Ordering::SeqCst);
        // The queue may be full for a moment: the lock on Design must not stay.
        for _ in 0..50 {
            match self
                .live_commands
                .try_send(internal(Command::SetSandboxOpen { open: false }))
            {
                Err(TrySendError::Full(_)) => std::thread::sleep(Duration::from_millis(20)),
                _ => break,
            }
        }
        (self.learn.end)();
    }
}

impl SandboxControl for SandboxHost {
    fn status(&self) -> SandboxStatus {
        match &*self.lock() {
            State::Closed { restore, notice } => SandboxStatus {
                restore: restore
                    .as_ref()
                    .map(|l| u32::try_from(l.commands.len()).unwrap_or(u32::MAX)),
                notice: notice.clone(),
                ..SandboxStatus::default()
            },
            State::Open(r) => SandboxStatus {
                open: true,
                read_only: self.read_only(r),
                owner: Some(r.owner),
                orphaned: false,
                edits: u32::try_from(r.log.load().commands.len()).unwrap_or(u32::MAX),
                committing: r.committing,
                restore: None,
                notice: None,
            },
        }
    }

    fn owner_view(&self) -> Option<(ClientId, Arc<EngineShared>)> {
        match &*self.lock() {
            State::Open(r) => Some((r.owner, r.shared.load_full())),
            State::Closed { .. } => None,
        }
    }

    fn enter(&self, client: ClientId, remote: bool, pin: Option<&str>) -> Result<(), ApiError> {
        let mut state = self.lock();
        if matches!(*state, State::Open(_)) {
            return Err(refuse("a sandbox is already open"));
        }
        if remote {
            if let Some(required) = &self.live.show.load().settings.design_pin {
                if pin != Some(required.as_str()) {
                    return Err(ApiError::Command {
                        error: CommandError::BadPin,
                    });
                }
            }
        }
        // A new sandbox replaces the one that was offered.
        klight_persist::remove_sandbox_log(&self.log_path);
        self.open(&mut state, client, SandboxLog::default())
    }

    fn submit(&self, env: CommandEnvelope) -> Result<(), ApiError> {
        let state = self.lock();
        let State::Open(r) = &*state else {
            return Err(refuse("no sandbox is open"));
        };
        if r.committing {
            return Err(refuse("the commit is on its way"));
        }
        r.tx.try_send(Msg::User(Box::new(env)))
            .map_err(|_| ApiError::Busy)
    }

    fn commit(&self, client: ClientId, id: u64) -> Result<CommandEnvelope, ApiError> {
        let mut state = self.lock();
        let State::Open(r) = &mut *state else {
            return Err(refuse("no sandbox is open"));
        };
        if r.owner != client {
            return Err(ApiError::Forbidden);
        }
        if r.committing {
            return Err(refuse("the commit is already on its way"));
        }
        // What the owner sent before is part of the commit.
        let (tx, rx) = crossbeam_channel::bounded(1);
        r.tx.send_timeout(Msg::Flush(tx), TAP_TIMEOUT)
            .map_err(|_| ApiError::Busy)?;
        let log = rx
            .recv_timeout(TAP_TIMEOUT)
            .map_err(|_| refuse("the sandbox did not answer"))?;
        r.committing = true;
        self.commit_id.store(id, Ordering::SeqCst);
        Ok(CommandEnvelope {
            id,
            source: CommandSource::Internal,
            command: Command::CommitSandbox {
                commands: log.commands,
            },
        })
    }

    fn discard(&self, client: ClientId, orphaned: bool) -> Result<(), ApiError> {
        let mut state = self.lock();
        match &*state {
            State::Open(r) if r.owner == client || orphaned => {
                self.close(&mut state);
                Ok(())
            }
            State::Open(_) => Err(ApiError::Forbidden),
            State::Closed { .. } => Err(refuse("no sandbox is open")),
        }
    }

    fn take_over(&self, client: ClientId, orphaned: bool) -> Result<(), ApiError> {
        match &mut *self.lock() {
            State::Open(r) if r.owner == client => Ok(()),
            State::Open(r) if orphaned => {
                // Whatever the old owner was learning is let go.
                (self.learn.end)();
                r.owner = client;
                Ok(())
            }
            State::Open(_) => Err(refuse("its owner is still there")),
            State::Closed { .. } => Err(refuse("no sandbox is open")),
        }
    }

    fn restore(&self, client: ClientId) -> Result<(), ApiError> {
        let mut state = self.lock();
        let log = match &mut *state {
            State::Closed { restore, .. } => restore.take(),
            State::Open(_) => return Err(refuse("a sandbox is already open")),
        };
        let Some(log) = log else {
            return Err(refuse("there is no saved sandbox"));
        };
        let r = self.open(&mut state, client, log);
        if let Err(ApiError::Sandbox { reason }) = &r {
            if let State::Closed { notice, .. } = &mut *state {
                *notice = Some(reason.clone());
            }
        }
        r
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
        let mut state = self.lock();
        match &result.result {
            // The live took the edits: the sandbox has done its work.
            Ok(_) => self.close(&mut state),
            Err(_) => {
                self.commit_id.store(0, Ordering::SeqCst);
                if let State::Open(r) = &mut *state {
                    r.committing = false;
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
        let mine = matches!(&*self.lock(), State::Open(r) if r.owner == client);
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
}

/// What a pass of the sandbox thread found.
enum Pass {
    Ok,
    /// It fell behind the live, or the live went away: start again.
    Behind,
}

impl Worker {
    fn run(mut self) {
        raise_lower_priority();
        self.save(true);
        let mut panics = 0u32;
        while !self.stop.load(Ordering::Relaxed) {
            let started = std::time::Instant::now();
            let outcome = catch_unwind(AssertUnwindSafe(|| self.pass()));
            match outcome {
                Ok(Pass::Ok) => {}
                Ok(Pass::Behind) => self.restart("it fell behind the live"),
                Err(_) => {
                    // Last line of defence: the live never sees it, and the
                    // sandbox starts again from a new copy and its log.
                    panics = panics.saturating_add(1);
                    tracing::error!(panics, "panic in the sandbox thread caught");
                    self.restart("it panicked");
                }
            }
            let hz = u64::from(self.sandbox.engine().show().settings.tick_hz.clamp(1, 1000));
            let period = Duration::from_micros(1_000_000 / hz);
            if let Some(left) = period.checked_sub(started.elapsed()) {
                std::thread::sleep(left);
            }
        }
    }

    /// One tick: what the live did, what the user did, then the tick. It may
    /// be late (the live comes first): ticks are skipped, not caught up.
    fn pass(&mut self) -> Pass {
        let now = self.clock.now_us();
        loop {
            match self.mirror_rx.try_recv() {
                Ok(m) => self.sandbox.mirror(m.now_us, &m.env),
                Err(crossbeam_channel::TryRecvError::Empty) => break,
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    return if self.stop.load(Ordering::Relaxed) {
                        Pass::Ok
                    } else {
                        Pass::Behind
                    };
                }
            }
        }
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::User(env) => {
                    let active = live_active(&self.live);
                    let r = self.sandbox.apply(now, &active, *env);
                    // The log is up to date before the answer goes out.
                    if r_changed(&self.log, &self.sandbox) {
                        self.log.store(Arc::new(self.sandbox.log()));
                    }
                    if let Err(TrySendError::Full(_)) = self.results.try_send(r) {
                        tracing::warn!("sandbox result dropped: consumer too slow");
                    }
                }
                Msg::Flush(reply) => {
                    let _ = reply.try_send(self.sandbox.log());
                }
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

    /// A new copy of the live with the edits so far replayed on it.
    fn restart(&mut self, why: &str) {
        tracing::warn!("sandbox restarts: {why}");
        let log = self.log.load_full();
        let (copy, mirror_rx) = match follow(&self.taps) {
            Ok(x) => x,
            Err(e) => {
                tracing::error!("sandbox cannot restart: {e}");
                // Try again on the next pass; the old engine goes on meanwhile.
                std::thread::sleep(Duration::from_millis(200));
                return;
            }
        };
        let mut sandbox = Sandbox::from_copy(copy.show, copy.config, &copy.state, copy.now_us);
        let active: Vec<FunctionId> = copy.state.active.iter().map(|a| a.id).collect();
        if let Err((at, e)) = sandbox.replay(copy.now_us, &active, &log) {
            // The edits no longer fit: what could be replayed stays.
            tracing::error!("sandbox log no longer applies at edit {}: {e}", at + 1);
        }
        self.log.store(Arc::new(sandbox.log()));
        self.shared.store(sandbox.engine().shared());
        self.sandbox = sandbox;
        self.mirror_rx = mirror_rx;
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
    fn a_damaged_log_is_not_offered() {
        let dir = tempfile::tempdir().unwrap();
        let path = klight_persist::sandbox_path(&dir.path().join("show.klight"));
        std::fs::write(&path, b"{ not json").unwrap();
        let r = rig_in(dir, OperatingMode::Show);
        let status = r.host.status();
        assert_eq!(status.restore, None);
        assert!(status.notice.is_some());
    }

    #[test]
    fn the_sandbox_starts_again_from_a_new_copy_and_its_log() {
        let r = rig();
        r.host.enter(OWNER, false, None).unwrap();
        assert!(r.user(1, new_scene(10)).result.is_ok());
        let first = r.host.owner_view().unwrap().1;
        // The thread restarts the way it does after a panic: the stream from
        // the live is dropped and the edits are replayed on a new copy.
        let State::Open(running) = &*r.host.lock() else {
            panic!("closed")
        };
        let mut worker = Worker {
            sandbox: Sandbox::from_copy(
                r.live.show.load_full(),
                EngineConfig::default(),
                &Default::default(),
                0,
            ),
            mirror_rx: crossbeam_channel::bounded(1).1,
            rx: crossbeam_channel::bounded(1).1,
            shared: running.shared.clone(),
            log: running.log.clone(),
            stop: Arc::new(AtomicBool::new(false)),
            live: r.live.clone(),
            taps: r.host.taps.clone(),
            results: crossbeam_channel::bounded(1).0,
            clock: r.host.clock.clone(),
            log_path: r.host.log_path.clone(),
            saved: None,
        };
        worker.restart("test");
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
}
