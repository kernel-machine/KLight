//! Sandbox (SPEC §8.5): editing during a live show without touching the
//! lights.
//!
//! A [`Sandbox`] is a second [`Engine`] on a copy of the live show and of its
//! runtime state. It follows the live (every command the live accepts is
//! applied to it as well, with the same musical clock) while the user edits
//! and plays on top. What the live is playing, and everything that playing
//! uses, cannot be edited here, so that the commit never changes what is on
//! stage; it can be played, and what the user plays is *detached* from the
//! live until it is told to follow it again.
//!
//! Everything in this module is pure and deterministic: no threads, no I/O.
//! The host (`klight-engine`) drives it from its own thread.

use std::collections::BTreeSet;
use std::sync::Arc;

use std::sync::atomic::Ordering;

use klight_model::function::{Function, FunctionKind, Target, ValueSource};
use klight_model::runtime::RuntimeState;
use klight_model::vc::{SliderMode, WidgetKind};
use klight_model::{
    Command, CommandEnvelope, CommandError, CommandOutcome, CommandResult, CommandSource,
    FixtureId, FolderId, FunctionId, GroupId, OperatingMode, PaletteId, PatchedFixture,
    SandboxItem, SandboxLog, Show, UniverseId, WidgetId,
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

/// The console widgets bound to a function that plays on the live: they work
/// in the sandbox but cannot be edited, moved or deleted (SPEC §8.5). In show
/// order.
pub fn locked_widgets(show: &Show, frozen: &Frozen) -> Vec<WidgetId> {
    let mut out = Vec::new();
    show.virtual_console.for_each(&mut |w| {
        if w.bound_function()
            .into_iter()
            .chain(w.patterns())
            .any(|f| frozen.functions.contains(&f))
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
            Command::RemoveFunctions { ids } | Command::MoveFunctions { ids, .. } => {
                functions.extend(ids.iter().copied());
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

/// The functions a runtime state says are playing.
fn active_ids(live: &RuntimeState) -> Vec<FunctionId> {
    live.active.iter().map(|a| a.id).collect()
}

/// The DMX addresses `fixture` takes: universe, first (1-based) and one past
/// the last. `defs` finds the definition when `show` does not have it yet.
fn fixture_span(
    show: &Show,
    fixture: &PatchedFixture,
    defs: &[&klight_model::FixtureDefinition],
) -> Option<(UniverseId, u16, u16)> {
    let footprint = klight_model::validate::footprint(show, fixture).or_else(|| {
        defs.iter()
            .find(|d| d.key() == fixture.definition)
            .and_then(|d| d.mode(&fixture.mode))
            .map(klight_model::ModeDef::footprint)
    })?;
    Some((
        fixture.universe,
        fixture.address,
        fixture.address.saturating_add(footprint),
    ))
}

/// A raw channel (Simple Desk or channel fader) the live holds in `span`.
fn raw_held(live: &RuntimeState, span: (UniverseId, u16, u16)) -> Option<String> {
    let (universe, first, end) = span;
    live.channels
        .iter()
        .find(|c| c.universe == universe && c.address >= first && c.address < end)
        .map(|c| format!("channel {}.{} is held on the live", universe.0, c.address))
}

fn in_group(show: &Show, group: GroupId, fixture: FixtureId) -> bool {
    show.group(group)
        .is_some_and(|g| g.members.iter().any(|m| m.fixture == fixture))
}

/// What runs on the live and is related to `fixture`, if anything (SPEC §8.5,
/// *Fixtures in the sandbox*): a function playing that uses it, a group of
/// one included, a palette button applied to it, the programmer, or a raw
/// channel held on its addresses. Named, for the message.
pub fn fixture_in_use(
    live_show: &Show,
    live: &RuntimeState,
    frozen: &Frozen,
    fixture: FixtureId,
) -> Option<String> {
    let f = live_show.fixture(fixture)?;
    let name = format!("fixture {}", f.name);
    if frozen.fixtures.contains(&fixture) {
        let by = live
            .active
            .iter()
            .find(|a| {
                let mut used = Frozen::default();
                closure(live_show, a.id, &mut used);
                used.fixtures.contains(&fixture)
            })
            .map_or_else(String::new, |a| {
                format!(" (used by {})", function_name(live_show, a.id))
            });
        return Some(format!("{name}{by}"));
    }
    for w in &live.palettes {
        let button = live_show.virtual_console.find(*w);
        if let Some(b) = button.filter(|b| {
            b.props
                .group
                .is_some_and(|g| in_group(live_show, g, fixture))
        }) {
            return Some(format!("{name} (palette button {})", b.props.label));
        }
    }
    let programmed = live.programmer.iter().any(|e| match e.target {
        Target::Fixture { id } | Target::Head { id, .. } => id == fixture,
        Target::Group { id } => in_group(live_show, id, fixture),
        Target::Scene => false,
    });
    if programmed {
        return Some(format!("{name} (the programmer of the live)"));
    }
    let held = fixture_span(live_show, f, &[]).and_then(|span| raw_held(live, span));
    held.map(|why| format!("{name} ({why})"))
}

/// Whether the live show has the definition `def` replaces and a fixture
/// related to something running uses it.
fn definition_in_use(
    live_show: &Show,
    live: &RuntimeState,
    frozen: &Frozen,
    def: &klight_model::FixtureDefinition,
) -> Option<String> {
    let key = def.key();
    let old = live_show.definitions.iter().find(|d| d.key() == key)?;
    if old == def {
        return None;
    }
    live_show
        .fixtures
        .iter()
        .filter(|f| f.definition == key)
        .find_map(|f| fixture_in_use(live_show, live, frozen, f.id))
}

/// Why `current` (the fixture as the sandbox has it, with the definition and
/// mode it may have changed) cannot go to `address`: the same rule as
/// changing its patch. Something on the live is related to a fixture of the
/// live, or the live holds raw channels where it would go, measured with the
/// footprint it has in `span_show` (or in `defs`, the definitions the sandbox
/// imported).
fn readdress_blocker(
    span_show: &Show,
    live_show: &Show,
    live: &RuntimeState,
    frozen: &Frozen,
    current: &PatchedFixture,
    address: u16,
    defs: &[&klight_model::FixtureDefinition],
) -> Option<String> {
    let moved = PatchedFixture {
        address,
        ..current.clone()
    };
    let old = live_show.fixture(current.id);
    if old == Some(&moved) {
        return None;
    }
    if let Some(why) = old.and_then(|_| fixture_in_use(live_show, live, frozen, current.id)) {
        return Some(why);
    }
    fixture_span(span_show, &moved, defs)
        .and_then(|s| raw_held(live, s))
        .map(|why| format!("fixture {} ({why})", moved.name))
}

/// Whether the patch of `fixture` changes where its channels are.
fn moves(old: &PatchedFixture, new: &PatchedFixture) -> bool {
    (old.universe, old.address, &old.mode, &old.definition)
        != (new.universe, new.address, &new.mode, &new.definition)
}

/// What a commit that patches or unpatches fixtures would change on stage,
/// named (SPEC §8.5): a fixture something running on the live is related to,
/// or a fixture that would land on raw channels the live holds.
pub fn fixture_blockers(
    live_show: &Show,
    live: &RuntimeState,
    commands: &[Command],
) -> Vec<String> {
    let frozen = frozen(live_show, &active_ids(live));
    let defs: Vec<&klight_model::FixtureDefinition> = commands
        .iter()
        .filter_map(|c| match c {
            Command::ImportDefinition { definition } => Some(definition.as_ref()),
            _ => None,
        })
        .collect();
    let mut out = BTreeSet::new();
    for (i, c) in commands.iter().enumerate() {
        match c {
            Command::PatchFixture { fixture, .. } => {
                let old = live_show.fixture(fixture.id);
                if old == Some(fixture) {
                    continue;
                }
                if let Some(why) =
                    old.and_then(|_| fixture_in_use(live_show, live, &frozen, fixture.id))
                {
                    out.insert(why);
                }
                if old.is_none_or(|o| moves(o, fixture)) {
                    let held =
                        fixture_span(live_show, fixture, &defs).and_then(|s| raw_held(live, s));
                    if let Some(why) = held {
                        out.insert(format!("fixture {} ({why})", fixture.name));
                    }
                }
            }
            Command::UnpatchFixture { id } => {
                if let Some(why) = fixture_in_use(live_show, live, &frozen, *id) {
                    out.insert(why);
                }
            }
            Command::ReaddressFixtures { moves } => {
                for m in moves {
                    // The fixture as the commands before this one left it:
                    // patched (or re-patched) by the sandbox, or as the live has it.
                    let current = commands
                        .get(..i)
                        .unwrap_or_default()
                        .iter()
                        .rev()
                        .find_map(|c| match c {
                            Command::PatchFixture { fixture, .. } if fixture.id == m.fixture => {
                                Some(fixture)
                            }
                            _ => None,
                        })
                        .or_else(|| live_show.fixture(m.fixture));
                    let why = current.and_then(|f| {
                        readdress_blocker(live_show, live_show, live, &frozen, f, m.address, &defs)
                    });
                    if let Some(why) = why {
                        out.insert(why);
                    }
                }
            }
            Command::UnpatchFixtures { ids } => {
                out.extend(
                    ids.iter()
                        .filter_map(|id| fixture_in_use(live_show, live, &frozen, *id)),
                );
            }
            Command::ImportDefinition { definition } => {
                if let Some(why) = definition_in_use(live_show, live, &frozen, definition) {
                    out.insert(why);
                }
            }
            _ => {}
        }
    }
    out.into_iter().collect()
}

/// Whether a sandbox user may send `cmd` (SPEC §8.5): everything, except
/// editing or deleting what is playing on the live and what it uses, changing
/// fixtures something running on the live is related to, and what belongs to
/// the live (universes, settings, areas, loading, the musical clock). `show`
/// is the sandbox show; `frozen` is worked out lazily, only for the commands
/// that need it.
pub fn check_user_command(
    show: &Show,
    live_show: &Show,
    live: &RuntimeState,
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
        | Command::AddArea { .. }
        | Command::RenameArea { .. }
        | Command::DeleteArea { .. }
        | Command::SetAreaCalibration { .. }
        | Command::CalibrateAreaEdge { .. } => Err(unavailable(
            "the universes, the show settings and the areas",
        )),
        Command::PatchFixture { fixture, .. } => {
            // A fixture the live does not have is added at the commit.
            let Some(old) = live_show.fixture(fixture.id) else {
                return Ok(());
            };
            if old == fixture {
                return Ok(());
            }
            if let Some(why) = fixture_in_use(live_show, live, &frozen(), fixture.id) {
                return Err(read_only(why));
            }
            if moves(old, fixture) {
                let held = fixture_span(show, fixture, &[]).and_then(|s| raw_held(live, s));
                if let Some(why) = held {
                    return Err(read_only(format!("fixture {} ({why})", fixture.name)));
                }
            }
            Ok(())
        }
        Command::ReaddressFixtures { moves } => {
            let frozen = frozen();
            // A fixture the live does not have is checked at the commit.
            let blocker = moves.iter().find_map(|m| {
                live_show.fixture(m.fixture)?;
                let current = show.fixture(m.fixture)?;
                readdress_blocker(show, live_show, live, &frozen, current, m.address, &[])
            });
            match blocker {
                Some(why) => Err(read_only(why)),
                None => Ok(()),
            }
        }
        Command::UnpatchFixture { id } => match fixture_in_use(live_show, live, &frozen(), *id) {
            Some(why) => Err(read_only(why)),
            None => Ok(()),
        },
        Command::UnpatchFixtures { ids } => {
            let frozen = frozen();
            let blocked: Vec<String> = ids
                .iter()
                .filter_map(|id| fixture_in_use(live_show, live, &frozen, *id))
                .collect();
            if blocked.is_empty() {
                Ok(())
            } else {
                Err(read_only(blocked.join(", ")))
            }
        }
        Command::ImportDefinition { definition } => {
            match definition_in_use(live_show, live, &frozen(), definition) {
                Some(why) => Err(read_only(why)),
                None => Ok(()),
            }
        }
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
        // Moving a function into a folder edits it, like deleting it.
        Command::RemoveFunctions { ids } | Command::MoveFunctions { ids, .. } => {
            let frozen = frozen();
            match ids.iter().find(|id| frozen.functions.contains(id)) {
                Some(id) => Err(read_only(function_name(show, *id))),
                None => Ok(()),
            }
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
        // Playing is allowed on everything, what the live plays included: it
        // only reaches the sandbox engine (SPEC §8.5).
        _ => Ok(()),
    }
}

/// What the sandbox user has detached from the live (SPEC §8.5): the commands
/// of the live that act on it are not applied to it in the sandbox.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Detached {
    pub functions: BTreeSet<FunctionId>,
    pub faders: BTreeSet<WidgetId>,
    pub palettes: BTreeSet<WidgetId>,
}

impl Detached {
    pub fn contains(&self, item: SandboxItem) -> bool {
        match item {
            SandboxItem::Function { id } => self.functions.contains(&id),
            SandboxItem::Fader { widget } => self.faders.contains(&widget),
            SandboxItem::Palette { widget } => self.palettes.contains(&widget),
        }
    }

    fn insert(&mut self, item: SandboxItem) {
        match item {
            SandboxItem::Function { id } => self.functions.insert(id),
            SandboxItem::Fader { widget } => self.faders.insert(widget),
            SandboxItem::Palette { widget } => self.palettes.insert(widget),
        };
    }

    fn remove(&mut self, item: SandboxItem) {
        match item {
            SandboxItem::Function { id } => self.functions.remove(&id),
            SandboxItem::Fader { widget } => self.faders.remove(&widget),
            SandboxItem::Palette { widget } => self.palettes.remove(&widget),
        };
    }

    /// Every item, functions first.
    pub fn items(&self) -> Vec<SandboxItem> {
        let functions = self
            .functions
            .iter()
            .map(|&id| SandboxItem::Function { id });
        let faders = self
            .faders
            .iter()
            .map(|&widget| SandboxItem::Fader { widget });
        let palettes = self
            .palettes
            .iter()
            .map(|&widget| SandboxItem::Palette { widget });
        functions.chain(faders).chain(palettes).collect()
    }

    pub fn len(&self) -> usize {
        self.functions.len() + self.faders.len() + self.palettes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// What a runtime command acts on by name: a function, the channel fader or
/// the palette button it moves, or the function of the widget it plays.
/// Commands that act on many (*Stop all*, the releases of a frame or of all
/// faders) name nothing: the engine leaves the detached ones alone itself.
pub fn targets(show: &Show, cmd: &Command) -> Option<SandboxItem> {
    match cmd {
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
        | Command::StepFunction { id, .. }
        | Command::ChaserGoTo { id, .. } => Some(SandboxItem::Function { id: *id }),
        Command::SelectAnimationPattern { function, .. } => {
            Some(SandboxItem::Function { id: *function })
        }
        Command::WidgetPress { id }
        | Command::WidgetRelease { id }
        | Command::WidgetSetValue { id, .. }
        | Command::WidgetSetPosition { id, .. } => widget_item(show.virtual_console.find(*id)?),
        Command::ReleaseWidgetChannels { widget } => show
            .virtual_console
            .find(*widget)
            .filter(|w| w.holds_channels())
            .map(|w| SandboxItem::Fader { widget: w.id }),
        _ => None,
    }
}

/// What playing the console widget `w` acts on: the channel fader or the
/// palette button itself, or the function it is bound to. The clients mark a
/// widget detached with it.
pub fn widget_item(w: &klight_model::vc::Widget) -> Option<SandboxItem> {
    match w.kind {
        WidgetKind::Slider {
            mode: SliderMode::Channel,
        } => Some(SandboxItem::Fader { widget: w.id }),
        WidgetKind::Button { action } if action.is_palette() => {
            Some(SandboxItem::Palette { widget: w.id })
        }
        WidgetKind::XyPad if w.is_position_pad() => Some(SandboxItem::Fader { widget: w.id }),
        _ => w.bound_function().map(|id| SandboxItem::Function { id }),
    }
}

/// Everything playing the console widget `w` can act on: each movement
/// pattern of an animation widget (SPEC §7.6), else [`widget_item`]. The
/// clients mark a widget detached when one of them is, and *Follow live*
/// gives all of them back.
pub fn widget_items(show: &Show, w: &klight_model::vc::Widget) -> Vec<SandboxItem> {
    let patterns = show.animation_patterns(w.id);
    if !patterns.is_empty() {
        return patterns
            .into_iter()
            .map(|id| SandboxItem::Function { id })
            .collect();
    }
    widget_item(w).into_iter().collect()
}

/// What changed between two runtime states of the sandbox: the functions
/// started, stopped or moved, the channel faders taken, released or moved,
/// the palette buttons applied or removed.
fn changed(before: &RuntimeState, after: &RuntimeState) -> Vec<SandboxItem> {
    let mut out = Vec::new();
    let functions: BTreeSet<FunctionId> = before
        .active
        .iter()
        .chain(&after.active)
        .map(|a| a.id)
        .collect();
    for id in functions {
        let b = before.active.iter().find(|a| a.id == id);
        let a = after.active.iter().find(|a| a.id == id);
        let o = |s: &RuntimeState| {
            s.effect_overrides
                .iter()
                .find(|o| o.function == id)
                .cloned()
        };
        if b != a || o(before) != o(after) {
            out.push(SandboxItem::Function { id });
        }
    }
    let faders: BTreeSet<WidgetId> = before
        .faders
        .iter()
        .chain(&after.faders)
        .map(|f| f.widget)
        .collect();
    for widget in faders {
        let f = |s: &RuntimeState| s.faders.iter().find(|f| f.widget == widget).cloned();
        let held = |s: &RuntimeState| {
            s.channels
                .iter()
                .filter(|c| c.widget == Some(widget))
                .cloned()
                .collect::<Vec<_>>()
        };
        if f(before) != f(after) || held(before) != held(after) {
            out.push(SandboxItem::Fader { widget });
        }
    }
    let palettes: BTreeSet<WidgetId> = before
        .palettes
        .iter()
        .chain(&after.palettes)
        .copied()
        .collect();
    for widget in palettes {
        if before.palettes.contains(&widget) != after.palettes.contains(&widget) {
            out.push(SandboxItem::Palette { widget });
        }
    }
    out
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
    /// What the user played, which no longer follows the live.
    detached: Detached,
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
            live.rest(),
            now_us,
        )
    }

    /// Same, from a show, a state and what the channels rest at (see
    /// [`Engine::rest`]) taken earlier.
    pub fn from_copy(
        live_show: Arc<Show>,
        config: EngineConfig,
        state: &klight_model::RuntimeState,
        rest: &[u16],
        now_us: u64,
    ) -> Self {
        let mut engine = Engine::new(live_show.as_ref().clone(), config);
        engine.set_rest(rest);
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
            detached: Detached::default(),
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
        s.replay(now_us, &live.runtime_state(), log)?;
        Ok(s)
    }

    /// Applies the commands of a log as the user's, in order. Stops at the
    /// first one that is refused, returning its place.
    pub fn replay(
        &mut self,
        now_us: u64,
        live: &RuntimeState,
        log: &SandboxLog,
    ) -> Result<(), (usize, CommandError)> {
        for (i, command) in log.commands.iter().enumerate() {
            let r = self.apply(
                now_us,
                live,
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

    /// Replays edits this sandbox already accepted, on a new copy of the live
    /// (the supervisor restart, SPEC §8.5). What the live started since does
    /// not refuse them: an edit of a function the live plays now stays, and
    /// the commit is what waits for it to stop.
    pub fn replay_accepted(
        &mut self,
        now_us: u64,
        log: &SandboxLog,
    ) -> Result<(), (usize, CommandError)> {
        self.replay(now_us, &RuntimeState::default(), log)
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// What the user played, which no longer follows the live.
    pub fn detached(&self) -> &Detached {
        &self.detached
    }

    pub fn tick(&mut self, now_us: u64) {
        self.engine.tick(now_us);
    }

    /// Follows the live: a command the live engine accepted is applied here
    /// too, at the time the live applied it. What only the live can do (mode,
    /// hand-over, previews) is left out, and so is what acts on something the
    /// user detached; *Stop all*, releases and solo frames leave the detached
    /// items alone (SPEC §8.5).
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
        // A pattern press names the pattern, but it also stops the others:
        // the engine leaves a detached pattern alone and stops the rest.
        let pattern_press = matches!(env.command, Command::SelectAnimationPattern { .. });
        if !pattern_press
            && targets(self.engine.show(), &env.command).is_some_and(|i| self.detached.contains(i))
        {
            return Ok(());
        }
        // What the user deleted here cannot follow the live: the command is
        // left out instead of taken for a divergence (which would restart the
        // sandbox at every use of it on the live).
        if self.removed_here(&env.command) {
            return Ok(());
        }
        self.engine.protect(std::mem::take(&mut self.detached));
        let r = self.engine.apply(now_us, env.clone()).result.map(|_| ());
        self.detached = self.engine.unprotect();
        r
    }

    /// Whether `cmd` of the live acts on a function or a console widget the
    /// live show has and the sandbox user deleted.
    fn removed_here(&self, cmd: &Command) -> bool {
        let here = self.engine.show();
        let widget = match cmd {
            Command::WidgetPress { id }
            | Command::WidgetRelease { id }
            | Command::WidgetSetValue { id, .. }
            | Command::WidgetSetPosition { id, .. } => Some(*id),
            Command::ReleaseWidgetChannels { widget } => Some(*widget),
            _ => None,
        };
        if let Some(w) = widget {
            return self.live_show.virtual_console.find(w).is_some()
                && here.virtual_console.find(w).is_none();
        }
        // The patterns of an animation widget act through the widget: gone
        // here, the live's pattern buttons and pad have nothing to act on.
        if let Command::SelectAnimationPattern { widget, .. }
        | Command::SetAnimationFrame { widget, .. } = cmd
        {
            if self.live_show.virtual_console.find(*widget).is_some()
                && here.virtual_console.find(*widget).is_none()
            {
                return true;
            }
        }
        match targets(&self.live_show, cmd) {
            Some(SandboxItem::Function { id }) => {
                self.live_show.function(id).is_some() && here.function(id).is_none()
            }
            _ => false,
        }
    }

    /// A command of the sandbox user. `live` is the runtime state of the
    /// live now: what it plays cannot be edited here. Accepted edits are
    /// logged for the commit; what a runtime command plays is detached.
    pub fn apply(
        &mut self,
        now_us: u64,
        live: &RuntimeState,
        env: CommandEnvelope,
    ) -> CommandResult {
        let id = env.id;
        let source = env.source.clone();
        let done = |result| CommandResult { id, source, result };
        if let Command::SandboxFollowLive { item } = env.command {
            let warnings = self.follow_live(live, item);
            return done(Ok(CommandOutcome {
                warnings,
                show_seq: self.engine.shared().show_seq.load(Ordering::Relaxed),
            }));
        }
        let live_show = Arc::clone(&self.live_show);
        let frozen_now = || frozen(&live_show, &active_ids(live));
        // Several fixtures ticked together: the free ones go, each one the
        // live uses stays and is reported as if it had been removed alone.
        let mut env = env;
        let mut refused = Vec::new();
        if let Command::UnpatchFixtures { ids } = &env.command {
            let frozen = frozen_now();
            let (free, blocked): (Vec<_>, Vec<_>) = ids
                .iter()
                .map(|id| (*id, fixture_in_use(&live_show, live, &frozen, *id)))
                .partition(|(_, why)| why.is_none());
            if !free.is_empty() {
                refused = blocked
                    .into_iter()
                    .filter_map(|(_, why)| why.map(|w| read_only(w).to_string()))
                    .collect();
                env.command = Command::UnpatchFixtures {
                    ids: free.into_iter().map(|(id, _)| id).collect(),
                };
            }
        }
        if let Err(e) = check_user_command(
            self.engine.show(),
            &live_show,
            live,
            &frozen_now,
            &env.command,
        ) {
            return done(Err(e));
        }
        let before = Arc::clone(self.engine.show());
        let command = env.command.clone();
        let runtime_before = (!command.is_edit()).then(|| self.engine.runtime_state());
        // The user's commands have the highest priority: the operators of the
        // live that the sandbox follows do not hold its controls.
        let r = self.engine.apply(
            now_us,
            CommandEnvelope {
                source: CommandSource::Internal,
                ..env
            },
        );
        if let (Ok(_), Some(was)) = (&r.result, runtime_before) {
            let now = self.engine.runtime_state();
            let named = targets(self.engine.show(), &command);
            for item in named.into_iter().chain(changed(&was, &now)) {
                self.detached.insert(item);
            }
        }
        // An edit that took no undo step (nothing to move) leaves no entry.
        let stepped = !Arc::ptr_eq(&before, self.engine.show())
            || matches!(command, Command::Undo | Command::Redo);
        if r.result.is_ok() && command.is_edit() && stepped {
            self.record(&before, command);
        }
        done(r.result.map(|mut o| {
            o.warnings.splice(0..0, refused);
            o
        }))
    }

    /// Detached items (all of them with `None`) take at once the state they
    /// have on the live and follow it again.
    fn follow_live(&mut self, live: &RuntimeState, item: Option<SandboxItem>) -> Vec<String> {
        let items = match item {
            Some(i) => vec![i],
            None => self.detached.items(),
        };
        let mut warnings = Vec::new();
        for item in items {
            match item {
                SandboxItem::Function { id } => {
                    let running = live.active.iter().find(|a| a.id == id);
                    let overrides = live.effect_overrides.iter().find(|o| o.function == id);
                    warnings.extend(self.engine.follow_function(id, running, overrides));
                }
                SandboxItem::Fader { widget } => self.engine.follow_fader(widget, live),
                SandboxItem::Palette { widget } => self
                    .engine
                    .follow_palette(widget, live.palettes.contains(&widget)),
            }
            self.detached.remove(item);
        }
        warnings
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
