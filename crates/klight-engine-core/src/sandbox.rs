//! Sandbox (SPEC §8.5): editing during a live show without touching the
//! lights.
//!
//! A [`Sandbox`] is a second [`Engine`] on a copy of the live show and of its
//! runtime state. It follows the live (every command the live accepts is
//! applied to it as well, with the same musical clock) while the user edits
//! on top. What the live is playing, and everything that playing uses, is
//! read-only here, so that the commit never changes what is on stage.
//!
//! Everything in this module is pure and deterministic: no threads, no I/O.
//! The host (`klight-engine`) drives it from its own thread.

use std::collections::BTreeSet;
use std::sync::Arc;

use klight_model::function::{Function, FunctionKind, Target, ValueSource};
use klight_model::{
    Command, CommandEnvelope, CommandError, CommandResult, CommandSource, FixtureId, FolderId,
    FunctionId, GroupId, OperatingMode, PaletteId, SandboxLog, Show, WidgetId,
};

use crate::engine::{Engine, EngineConfig};

/// What the live is playing and everything that playing uses.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Frozen {
    pub functions: BTreeSet<FunctionId>,
    pub groups: BTreeSet<GroupId>,
    pub palettes: BTreeSet<PaletteId>,
    pub fixtures: BTreeSet<FixtureId>,
}

/// What one function uses directly.
#[derive(Debug, Default)]
struct Uses {
    functions: Vec<FunctionId>,
    groups: Vec<GroupId>,
    palettes: Vec<PaletteId>,
    fixtures: Vec<FixtureId>,
}

impl Uses {
    fn target(&mut self, t: &Target) {
        match t {
            Target::Fixture { id } | Target::Head { id, .. } => self.fixtures.push(*id),
            Target::Group { id } => self.groups.push(*id),
            Target::Scene => {}
        }
    }

    fn values(&mut self, values: &[klight_model::function::SceneValue]) {
        for v in values {
            self.target(&v.target);
            if let ValueSource::Palette { id } = &v.value {
                self.palettes.push(*id);
            }
        }
    }
}

fn direct_uses(f: &Function) -> Uses {
    let mut u = Uses::default();
    match &f.kind {
        FunctionKind::Scene(s) => {
            s.members.iter().for_each(|t| u.target(t));
            u.values(&s.values);
        }
        FunctionKind::Chaser(c) => u.functions.extend(c.steps.iter().map(|s| s.scene)),
        FunctionKind::CueList(l) => l.cues.iter().for_each(|c| u.values(&c.values)),
        FunctionKind::MovementEffect(m) => u.groups.push(m.group),
        FunctionKind::MatrixEffect(m) => u.groups.push(m.group),
        FunctionKind::Collection(c) => u.functions.extend(c.functions.iter().copied()),
    }
    u
}

/// The function `root` and everything it uses, steps and scenes included.
fn closure(show: &Show, root: FunctionId, out: &mut Frozen) {
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        if !out.functions.insert(id) {
            continue;
        }
        let Some(f) = show.function(id) else { continue };
        let u = direct_uses(f);
        pending.extend(u.functions);
        out.groups.extend(u.groups);
        out.palettes.extend(u.palettes);
        out.fixtures.extend(u.fixtures);
    }
    // The lights of the groups are used too.
    let groups: Vec<GroupId> = out.groups.iter().copied().collect();
    for g in groups {
        if let Some(group) = show.group(g) {
            out.fixtures.extend(group.members.iter().map(|m| m.fixture));
        }
    }
}

/// The functions playing on the live, with everything they use.
pub fn frozen(show: &Show, active: &[FunctionId]) -> Frozen {
    let mut out = Frozen::default();
    for id in active {
        closure(show, *id, &mut out);
    }
    out
}

/// The console widgets bound to a function that plays on the live: disabled
/// in the sandbox (SPEC §8.5). In show order.
pub fn disabled_widgets(show: &Show, frozen: &Frozen) -> Vec<WidgetId> {
    let mut out = Vec::new();
    show.virtual_console.for_each(&mut |w| {
        if w.bound_function()
            .is_some_and(|f| frozen.functions.contains(&f))
        {
            out.push(w.id);
        }
    });
    out
}

/// The functions of `active` that use (or are) what `commands` change: a
/// commit must wait until they stop (SPEC §8.5). Sorted, without repeats.
pub fn commit_blockers(
    show: &Show,
    active: &[FunctionId],
    commands: &[Command],
) -> Vec<FunctionId> {
    let mut functions: BTreeSet<FunctionId> = BTreeSet::new();
    let mut groups: BTreeSet<GroupId> = BTreeSet::new();
    let mut palettes: BTreeSet<PaletteId> = BTreeSet::new();
    let mut folders: BTreeSet<FolderId> = BTreeSet::new();
    for c in commands {
        match c {
            Command::SetFunction { function } => {
                functions.insert(function.id);
            }
            Command::RemoveFunction { id } => {
                functions.insert(*id);
            }
            Command::SetGroup { group } => {
                groups.insert(group.id);
            }
            Command::RemoveGroup { id } => {
                groups.insert(*id);
            }
            Command::SetPalette { palette } => {
                palettes.insert(palette.id);
            }
            Command::RemovePalette { id } => {
                palettes.insert(*id);
            }
            Command::RemoveFunctionFolder { id } => {
                folders.insert(*id);
            }
            _ => {}
        }
    }
    let mut blockers = BTreeSet::new();
    for id in active {
        let mut used = Frozen::default();
        closure(show, *id, &mut used);
        let moved_folder = folders.iter().any(|folder| {
            used.functions.iter().any(|f| {
                show.function(*f)
                    .is_some_and(|f| in_folder(show, f.folder, *folder))
            })
        });
        if used.functions.iter().any(|f| functions.contains(f))
            || used.groups.iter().any(|g| groups.contains(g))
            || used.palettes.iter().any(|p| palettes.contains(p))
            || moved_folder
        {
            blockers.insert(*id);
        }
    }
    blockers.into_iter().collect()
}

/// Whether `folder` is `inside` or one of its subfolders.
fn in_folder(show: &Show, folder: Option<FolderId>, inside: FolderId) -> bool {
    let mut at = folder;
    // Folders nest a few levels; the bound stops a loop in a damaged show.
    for _ in 0..64 {
        match at {
            Some(f) if f == inside => return true,
            Some(f) => at = show.folder(f).and_then(|x| x.parent),
            None => return false,
        }
    }
    false
}

fn read_only(what: impl std::fmt::Display) -> CommandError {
    CommandError::SandboxReadOnly {
        what: what.to_string(),
    }
}

fn unavailable(what: &str) -> CommandError {
    CommandError::SandboxUnavailable { what: what.into() }
}

fn function_name(show: &Show, id: FunctionId) -> String {
    show.function(id)
        .map_or_else(|| format!("function {}", id.0), |f| f.name.clone())
}

/// The widget `id` is bound to a function the live is playing.
fn widget_is_frozen(show: &Show, frozen: &Frozen, id: WidgetId) -> bool {
    show.virtual_console
        .find(id)
        .and_then(|w| w.bound_function())
        .is_some_and(|f| frozen.functions.contains(&f))
}

/// Whether a sandbox user may send `cmd` (SPEC §8.5): what is playing on the
/// live and what it uses is read-only, and the patch, the universes and the
/// clock belong to the live. `show` is the sandbox show; `frozen` is worked
/// out lazily, only for the commands that need it.
pub fn check_user_command(
    show: &Show,
    frozen: &dyn Fn() -> Frozen,
    cmd: &Command,
) -> Result<(), CommandError> {
    match cmd {
        Command::LoadShow { .. }
        | Command::SetShowSettings { .. }
        | Command::AddUniverse { .. }
        | Command::RenameUniverse { .. }
        | Command::RemoveUniverse { .. }
        | Command::SetUniverseOutput { .. }
        | Command::ImportDefinition { .. }
        | Command::PatchFixture { .. }
        | Command::UnpatchFixture { .. }
        | Command::AddArea { .. }
        | Command::RenameArea { .. }
        | Command::DeleteArea { .. }
        | Command::SetAreaCalibration { .. }
        | Command::CalibrateAreaEdge { .. } => Err(unavailable("the patch and the universes")),
        // The sandbox switches between editing (Design) and testing (Show) on
        // its own: that never touches the live.
        Command::SetSandboxOpen { .. } | Command::CommitSandbox { .. } => {
            Err(unavailable("opening or handing over a sandbox"))
        }
        Command::TapTempo
        | Command::SetBpm { .. }
        | Command::SetTempoSource { .. }
        | Command::ResumeSync
        | Command::ClockPulse { .. }
        | Command::LinkTempo { .. }
        | Command::Os2lBeat { .. } => Err(unavailable("the musical clock, which follows the live")),
        Command::StopAll => Err(unavailable("stopping all: the live is playing")),
        Command::SetFunction { function } => {
            if frozen().functions.contains(&function.id) {
                return Err(read_only(&function.name));
            }
            Ok(())
        }
        Command::RemoveFunction { id } => {
            if frozen().functions.contains(id) {
                return Err(read_only(function_name(show, *id)));
            }
            Ok(())
        }
        Command::SetGroup { group } => {
            if frozen().groups.contains(&group.id) {
                return Err(read_only(format!("group {}", group.name)));
            }
            Ok(())
        }
        Command::RemoveGroup { id } => {
            if frozen().groups.contains(id) {
                return Err(read_only(format!("group {}", id.0)));
            }
            Ok(())
        }
        Command::SetPalette { palette } => {
            if frozen().palettes.contains(&palette.id) {
                return Err(read_only(format!("palette {}", palette.name)));
            }
            Ok(())
        }
        Command::RemovePalette { id } => {
            if frozen().palettes.contains(id) {
                return Err(read_only(format!("palette {}", id.0)));
            }
            Ok(())
        }
        Command::RemoveFunctionFolder { id } => {
            // Its functions move to the parent folder: that edits them.
            let frozen = frozen();
            match frozen.functions.iter().find(|f| {
                show.function(**f)
                    .is_some_and(|f| in_folder(show, f.folder, *id))
            }) {
                Some(f) => Err(read_only(function_name(show, *f))),
                None => Ok(()),
            }
        }
        Command::SetVirtualConsole { console } => {
            let frozen = frozen();
            let mut kept = Ok(());
            show.virtual_console.for_each(&mut |w| {
                let bound = w
                    .bound_function()
                    .is_some_and(|f| frozen.functions.contains(&f));
                if bound && kept.is_ok() && console.find(w.id) != Some(w) {
                    kept = Err(read_only(format!("widget {}", w.id.0)));
                }
            });
            kept
        }
        Command::MoveWidgets { ids, .. }
        | Command::ReparentWidgets { ids, .. }
        | Command::ArrangeWidgets { ids, .. } => {
            let frozen = frozen();
            match ids.iter().find(|id| widget_is_frozen(show, &frozen, **id)) {
                Some(id) => Err(read_only(format!("widget {}", id.0))),
                None => Ok(()),
            }
        }
        Command::StoreProgrammerAsScene { id: Some(id), .. } => {
            if frozen().functions.contains(id) {
                return Err(read_only(function_name(show, *id)));
            }
            Ok(())
        }
        Command::StoreProgrammerInPalette { id: Some(id), .. } => {
            if frozen().palettes.contains(id) {
                return Err(read_only(format!("palette {}", id.0)));
            }
            Ok(())
        }
        Command::StartFunction { id }
        | Command::StopFunction { id }
        | Command::ToggleFunction { id }
        | Command::SetFunctionLevel { id, .. }
        | Command::SetFunctionSpeed { id, .. }
        | Command::SetEffectOverride { id, .. }
        | Command::ResetEffectOverrides { id }
        | Command::CueGo { id }
        | Command::CueBack { id }
        | Command::CuePause { id }
        | Command::CueGoTo { id, .. }
        | Command::ChaserGoTo { id, .. } => {
            if frozen().functions.contains(id) {
                return Err(read_only(function_name(show, *id)));
            }
            Ok(())
        }
        // The release always goes through: it lets go of what was pressed.
        Command::WidgetPress { id }
        | Command::WidgetSetValue { id, .. }
        | Command::WidgetSetPosition { id, .. } => {
            if widget_is_frozen(show, &frozen(), *id) {
                return Err(read_only(format!("widget {}", id.0)));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// A second engine following the live (SPEC §8.5).
pub struct Sandbox {
    engine: Engine,
    /// The live show when the sandbox was opened: the live structure is
    /// frozen while it is open, so this is also the show the commit meets.
    live_show: Arc<Show>,
    /// One group per undo step of the engine: a step may have made no entry
    /// (it stored what was already there) or several (a function and its
    /// palette), and an undo takes back the whole group.
    log: Vec<Vec<Command>>,
    undone: Vec<Vec<Command>>,
}

impl Sandbox {
    /// Copies the show and the runtime state of `live`, as they are at
    /// `now_us`. The copy edits like Design mode.
    pub fn open(live: &Engine, now_us: u64) -> Self {
        let live_show = Arc::clone(live.show());
        Self::from_copy(
            live_show,
            live.config().clone(),
            &live.runtime_state(),
            now_us,
        )
    }

    /// Same, from a show and a state taken earlier.
    pub fn from_copy(
        live_show: Arc<Show>,
        config: EngineConfig,
        state: &klight_model::RuntimeState,
        now_us: u64,
    ) -> Self {
        let mut engine = Engine::new(live_show.as_ref().clone(), config);
        for w in engine.restore(now_us, state) {
            tracing::warn!("sandbox restore: {w}");
        }
        let design = CommandEnvelope {
            id: 0,
            source: CommandSource::Internal,
            command: Command::SetMode {
                mode: OperatingMode::Design,
                pin: None,
            },
        };
        if let Err(e) = engine.apply(now_us, design).result {
            tracing::warn!("sandbox cannot enter its Design mode: {e}");
        }
        engine.tick(now_us);
        Self {
            engine,
            live_show,
            log: Vec::new(),
            undone: Vec::new(),
        }
    }

    /// Opens a sandbox and replays a saved log on it. The first command that
    /// no longer applies stops the replay and is returned with its place:
    /// the log no longer fits the live and is dropped (SPEC §8.5).
    pub fn reopen(
        live: &Engine,
        now_us: u64,
        log: &SandboxLog,
    ) -> Result<Self, (usize, CommandError)> {
        let mut s = Self::open(live, now_us);
        s.replay(now_us, &live.active_functions(), log)?;
        Ok(s)
    }

    /// Applies the commands of a log as the user's, in order. Stops at the
    /// first one that is refused, returning its place.
    pub fn replay(
        &mut self,
        now_us: u64,
        live_active: &[FunctionId],
        log: &SandboxLog,
    ) -> Result<(), (usize, CommandError)> {
        for (i, command) in log.commands.iter().enumerate() {
            let r = self.apply(
                now_us,
                live_active,
                CommandEnvelope {
                    id: 0,
                    source: CommandSource::Internal,
                    command: command.clone(),
                },
            );
            if let Err(e) = r.result {
                return Err((i, e));
            }
        }
        Ok(())
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn tick(&mut self, now_us: u64) {
        self.engine.tick(now_us);
    }

    /// Follows the live: a command the live engine accepted is applied here
    /// too, at the time the live applied it. What only the live can do (mode,
    /// hand-over, previews) is left out.
    ///
    /// An error means the sandbox refused what the live accepted: it no
    /// longer mirrors it, and the host starts it again.
    pub fn mirror(&mut self, now_us: u64, env: &CommandEnvelope) -> Result<(), CommandError> {
        if matches!(
            env.command,
            Command::SetMode { .. }
                | Command::SetSandboxOpen { .. }
                | Command::CommitSandbox { .. }
                | Command::SetPreview { .. }
                | Command::ClearPreview
        ) || env.command.is_edit()
        {
            return Ok(());
        }
        self.engine.apply(now_us, env.clone()).result.map(|_| ())
    }

    /// A command of the sandbox user. `live_active` is what the live is
    /// playing now: it is read-only here. Accepted edits are logged for the
    /// commit.
    pub fn apply(
        &mut self,
        now_us: u64,
        live_active: &[FunctionId],
        env: CommandEnvelope,
    ) -> CommandResult {
        let id = env.id;
        let source = env.source.clone();
        let done = |result| CommandResult { id, source, result };
        let frozen_now = || frozen(&self.live_show, live_active);
        if let Err(e) = check_user_command(self.engine.show(), &frozen_now, &env.command) {
            return done(Err(e));
        }
        let before = Arc::clone(self.engine.show());
        let command = env.command.clone();
        // The user's commands have the highest priority: the operators of the
        // live that the sandbox follows do not hold its controls.
        let r = self.engine.apply(
            now_us,
            CommandEnvelope {
                source: CommandSource::Internal,
                ..env
            },
        );
        // An edit that took no undo step (nothing to move) leaves no entry.
        let stepped = !Arc::ptr_eq(&before, self.engine.show())
            || matches!(command, Command::Undo | Command::Redo);
        if r.result.is_ok() && command.is_edit() && stepped {
            self.record(&before, command);
        }
        done(r.result)
    }

    fn record(&mut self, before: &Show, command: Command) {
        match command {
            Command::Undo => {
                if let Some(group) = self.log.pop() {
                    self.undone.push(group);
                }
            }
            Command::Redo => {
                if let Some(group) = self.undone.pop() {
                    self.log.push(group);
                }
            }
            // What these store depends on the programmer, which the live may
            // not share: the log keeps what they made.
            Command::StoreProgrammerAsScene { .. } | Command::StoreProgrammerInPalette { .. } => {
                self.undone.clear();
                let after = Arc::clone(self.engine.show());
                let mut group = Vec::new();
                for f in &after.functions {
                    if before.function(f.id) != Some(f) {
                        group.push(Command::SetFunction {
                            function: f.clone(),
                        });
                    }
                }
                for p in &after.palettes {
                    if before.palette(p.id) != Some(p) {
                        group.push(Command::SetPalette { palette: p.clone() });
                    }
                }
                // The engine took one undo step whatever it stored.
                self.log.push(group);
            }
            other => {
                self.undone.clear();
                self.log.push(vec![other]);
            }
        }
    }

    /// The edits made so far.
    pub fn log(&self) -> SandboxLog {
        SandboxLog {
            commands: self.log.iter().flatten().cloned().collect(),
        }
    }

    /// The command that hands the sandbox over to the live: send it to the
    /// live engine as an internal command (SPEC §8.5).
    pub fn commit_command(&self) -> Command {
        Command::CommitSandbox {
            commands: self.log().commands,
        }
    }
}
