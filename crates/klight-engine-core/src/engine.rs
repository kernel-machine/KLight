//! The engine: applies commands and computes DMX frames. Pure and
//! deterministic: time comes from the caller.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use klight_fixtures::convert::dmx16_to_degrees;
use klight_fixtures::{unorient_pan_tilt, Resolved, ShutterDimmer};
use klight_model::palette::FixturePaletteValues;
use klight_model::runtime::{
    clamp_focus, focus_from_pad, zoom_from_knob, ActiveFunction, AreaFocus, ChannelFader,
    ChannelOverride, ProgrammerEntry, RuntimeSnapshot, RuntimeState,
};
use klight_model::validate::{self, PatchError};
use klight_model::vc::{
    speed_from_fader, step_page, ButtonAction, ChannelBinding, FramePage, SliderMode, Widget,
    WidgetKind,
};
use klight_model::{
    Area, AreaCalibration, AreaEdge, AreaId, Attribute, ChannelRef, Command, CommandEnvelope,
    CommandError, CommandOutcome, CommandResult, CommandSource, ControlKey, FixtureArea, FixtureId,
    Function, FunctionId, FunctionKind, GroupId, OperatingMode, Palette, PaletteId, Scene,
    SceneValue, Show, SyncSource, Target, TimeValue, UniverseId, ValueSource, WidgetId,
    UNIVERSE_SIZE,
};
use klight_model::{EffectOverride, EffectOverrides, PatternSelection};

use crate::compile::{
    CompiledFunction, CompiledMatrix, CompiledMovement, CompiledScene, CompiledShow,
    LogicalChannel, Merge, Role, StepContent, NO_ADDR, NO_CHANNEL,
};
use crate::console_edit::{
    add_widgets, apply_arrange, apply_move, check_console, check_parent_page, duplicate_widgets,
    find_mut, plan_arrange, plan_move, reparent_widgets,
};
use crate::effects::{
    cycle_turns, effect_size, movement_size, render_matrix, render_movement, Focus,
};
use crate::faders::{self, ChannelBytes, CompiledFader, FaderTarget};
use crate::frame::{DmxFrame, FrameSlot};
use crate::live::{self, LivePalette};
use crate::music::MusicClock;
use crate::playback::{
    scale, speed_rate, ChaserState, Ctx, CueState, FnClock, Layer, Playback, PlaybackKind,
    SceneInstance, StepCursor,
};
use crate::raw::{self, apply_raw_channels, RawChannel, RawUniverse};
use crate::scene_edit::{add_scene_members, remove_scene_member};
use crate::shared::{EngineShared, FaderMeter, UniverseOutput};
use crate::shuffle::seed_for;

#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Maximum commands applied per tick (the rest wait for the next tick).
    pub max_commands_per_tick: usize,
    pub undo_limit: usize,
    /// The host runs an Ableton Link driver: without one Link cannot be the
    /// tempo source.
    pub link_available: bool,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            max_commands_per_tick: 256,
            undo_limit: 100,
            link_available: false,
        }
    }
}

type EditResult = Result<Vec<String>, CommandError>;

/// Why Link is refused without a driver (see [`EngineConfig::link_available`]).
const NO_LINK: &str = "this engine was built without Ableton Link";

/// How long a preview lasts after the last time it was sent: an editor that
/// goes away (closed page, lost connection) leaves nothing on the lights.
pub const PREVIEW_HOLD_US: u64 = 3_000_000;

#[derive(Debug)]
struct Runtime {
    mode: OperatingMode,
    /// A sandbox is open (SPEC §8.5): Design mode cannot be entered.
    sandbox_open: bool,
    grand_master: f32,
    blackout: bool,
    playbacks: Vec<Playback>,
    pool: Vec<SceneInstance>,
    base: Layer,
    effects: Layer,
    /// Palettes applied by console buttons (SPEC §8.2, layer 3).
    palettes: Layer,
    /// The palette buttons applied or fading out, in the order pressed.
    live: Vec<LivePalette>,
    /// What the animation widgets changed in the effects, by function.
    overrides: Vec<EffectOverrides>,
    /// The pattern each animation widget acts on (SPEC §7.6).
    pattern_selection: Vec<PatternSelection>,
    /// Work layer to merge the scenes of a collection.
    mix: Layer,
    programmer: Layer,
    programmer_entries: Vec<ProgrammerEntry>,
    /// Values an editor is trying out, on top of the other layers.
    preview: Layer,
    preview_values: Vec<SceneValue>,
    preview_members: Vec<Target>,
    /// When the preview ends unless renewed; `None` without one.
    preview_until: Option<u64>,
    /// Raw channels per universe (parallel to `compiled.universes`).
    raw: Vec<RawUniverse>,
    /// The channel faders, in the order of `compiled.faders`.
    faders: Vec<FaderState>,
    /// What each channel gives when no layer sets it: its default, but for pan
    /// and tilt where they last were (see [`hold_positions`]).
    rest: Vec<u16>,
    /// When `rest` was noted: the time of the last tick.
    rest_us: u64,
    merged: Vec<u16>,
    music: MusicClock,
    holds: BTreeMap<ControlKey, u8>,
    next_order: u64,
    /// Levels set while a function was inactive (applied when it starts).
    pending_levels: BTreeMap<FunctionId, f32>,
    /// The focus of every area of the show, in the order of `Show::areas`
    /// (the slot a compiled movement names).
    focus: Vec<FocusSlot>,
    /// The page each paged frame shows (frames on page 0 are not listed).
    frame_pages: Vec<FramePage>,
}

/// A channel fader as it stands.
#[derive(Debug, Clone, Copy)]
struct FaderState {
    widget: WidgetId,
    /// Where it was last moved to (a position pad: its pan).
    level: f32,
    /// A position pad: where its tilt was last moved to.
    tilt: f32,
    taken: bool,
    /// Times it lost its channels.
    releases: u32,
    /// Work flag of [`Engine::sync_faders`].
    holds: bool,
}

impl FaderState {
    /// Where a saved fader (or pad) was, ignoring what is not a level.
    fn set_position(&mut self, saved: &ChannelFader) {
        if saved.level.is_finite() {
            self.level = saved.level.clamp(0.0, 1.0);
        }
        if saved.tilt.is_finite() {
            self.tilt = saved.tilt.clamp(0.0, 1.0);
        }
    }

    fn new(widget: WidgetId) -> Self {
        Self {
            widget,
            level: 0.0,
            tilt: 0.0,
            taken: false,
            releases: 0,
            holds: false,
        }
    }
}

/// Where a fixture points on each axis (`None`: it does not move on it).
type Aim = (Option<f32>, Option<f32>);

/// The focus of one area and the glide it is making.
#[derive(Debug, Clone, Copy)]
struct FocusSlot {
    area: AreaId,
    from: Focus,
    target: Focus,
    now: Focus,
    start_us: u64,
    glide_us: u64,
}

impl FocusSlot {
    fn whole(area: AreaId) -> Self {
        Self {
            area,
            from: Focus::WHOLE,
            target: Focus::WHOLE,
            now: Focus::WHOLE,
            start_us: 0,
            glide_us: 0,
        }
    }

    /// Moves the focus to where it is `now_us`; true when it arrives at its
    /// target (a glide in between changes nothing the clients are told: they
    /// learn the target when it is set and the position when it is reached,
    /// so that a glide costs no snapshot per tick).
    fn advance(&mut self, now_us: u64) -> bool {
        if self.now == self.target {
            return false;
        }
        let t = if self.glide_us == 0 {
            1.0
        } else {
            (now_us.saturating_sub(self.start_us) as f64 / self.glide_us as f64).min(1.0) as f32
        };
        let mix = |a: f32, b: f32| a + (b - a) * t;
        if t >= 1.0 {
            self.now = self.target;
            return true;
        }
        self.now = Focus {
            x: mix(self.from.x, self.target.x),
            y: mix(self.from.y, self.target.y),
            zoom: mix(self.from.zoom, self.target.zoom),
        };
        false
    }

    /// Starts a glide to `target` from where the focus is.
    fn go_to(&mut self, target: Focus, now_us: u64, glide_us: u64) {
        self.from = self.now;
        self.target = target;
        self.start_us = now_us;
        self.glide_us = glide_us;
        self.advance(now_us);
    }
}

pub struct Engine {
    show: Arc<Show>,
    compiled: Arc<CompiledShow>,
    shared: Arc<EngineShared>,
    undo: Vec<Arc<Show>>,
    redo: Vec<Arc<Show>>,
    /// While a sandbox commit replays: the one show every edit applies to,
    /// without recompiling (SPEC §8.5). `None` the rest of the time.
    batch: Option<Show>,
    /// The show `batch` is compiled to, once a patch edit of the replay has
    /// changed the fixtures the widget helpers read. `None` otherwise.
    batch_compiled: Option<Arc<CompiledShow>>,
    /// In a sandbox engine, while it follows a command of the live: what the
    /// user detached, which *Stop all*, the releases and solo frames of the
    /// live leave alone (SPEC §8.5). Empty in the live engine.
    protected: crate::sandbox::Detached,
    rt: Runtime,
    frames: Vec<DmxFrame>,
    outputs: Vec<Arc<FrameSlot>>,
    /// The meters published in `shared.faders`, in the order of
    /// `compiled.faders`.
    meters: Arc<Vec<FaderMeter>>,
    scratch: Vec<Resolved>,
    scratch_pairs: Vec<(u32, u16)>,
    dirty: bool,
    seq: u64,
    now_us: u64,
    config: EngineConfig,
}

fn f32_to16(v: f32) -> u16 {
    klight_fixtures::convert::unit_to16(v)
}

fn finite01(v: f32, what: &str) -> Result<f32, CommandError> {
    if v.is_finite() && (0.0..=1.0).contains(&v) {
        Ok(v)
    } else {
        Err(CommandError::invalid(format!(
            "{what} must be between 0 and 1"
        )))
    }
}

/// Refuses sources below the operator's priority.
fn operator_only(source: &CommandSource) -> Result<(), CommandError> {
    if source.priority() < CommandSource::LocalUi.priority() {
        return Err(CommandError::NotPermitted);
    }
    Ok(())
}

/// Refuses everything but the host itself (the sandbox hand-over, SPEC §8.5).
fn internal_only(source: &CommandSource) -> Result<(), CommandError> {
    match source {
        CommandSource::Internal => Ok(()),
        _ => Err(CommandError::NotPermitted),
    }
}

/// Refuses time reports from anything but the inputs that measure the time:
/// they drive the clock without the operator's take over.
fn time_source_only(source: &CommandSource) -> Result<(), CommandError> {
    match source {
        CommandSource::TimeSource { .. } | CommandSource::Internal => Ok(()),
        _ => Err(CommandError::NotPermitted),
    }
}

impl Engine {
    pub fn new(mut show: Show, config: EngineConfig) -> Self {
        // The show read at boot does not come through `LoadShow`: it gets the
        // same check, or one bad key would lock the mappings.
        for w in show.drop_refused_mappings() {
            tracing::warn!("{w}");
        }
        let show = Arc::new(show);
        let shared = Arc::new(EngineShared::new(show.clone()));
        let mut e = Self {
            compiled: Arc::new(CompiledShow::default()),
            show,
            shared,
            undo: Vec::new(),
            redo: Vec::new(),
            batch: None,
            batch_compiled: None,
            protected: crate::sandbox::Detached::default(),
            rt: Runtime {
                mode: OperatingMode::Design,
                sandbox_open: false,
                grand_master: 1.0,
                blackout: false,
                playbacks: Vec::with_capacity(256),
                pool: Vec::with_capacity(256),
                base: Layer::default(),
                effects: Layer::default(),
                palettes: Layer::default(),
                live: Vec::with_capacity(64),
                overrides: Vec::with_capacity(64),
                pattern_selection: Vec::new(),
                mix: Layer::default(),
                programmer: Layer::default(),
                programmer_entries: Vec::new(),
                preview: Layer::default(),
                preview_values: Vec::new(),
                preview_members: Vec::new(),
                preview_until: None,
                raw: Vec::new(),
                faders: Vec::new(),
                rest: Vec::new(),
                rest_us: 0,
                merged: Vec::new(),
                music: MusicClock::new(120.0),
                holds: BTreeMap::new(),
                next_order: 0,
                pending_levels: BTreeMap::new(),
                focus: Vec::new(),
                frame_pages: Vec::new(),
            },
            frames: Vec::new(),
            outputs: Vec::new(),
            meters: Arc::new(Vec::new()),
            scratch: Vec::with_capacity(64),
            scratch_pairs: Vec::with_capacity(64),
            dirty: true,
            seq: 0,
            now_us: 0,
            config,
        };
        e.recompile();
        e.publish_snapshot();
        e
    }

    pub fn shared(&self) -> Arc<EngineShared> {
        self.shared.clone()
    }

    pub fn show(&self) -> &Arc<Show> {
        &self.show
    }

    pub fn compiled(&self) -> &CompiledShow {
        &self.compiled
    }

    pub fn config(&self) -> &EngineConfig {
        &self.config
    }

    /// Last computed frame of a universe.
    pub fn frame(&self, id: klight_model::UniverseId) -> Option<&DmxFrame> {
        let i = self.compiled.universe_index(id)?;
        self.frames.get(i)
    }

    pub fn runtime_state(&self) -> RuntimeState {
        RuntimeState {
            mode: self.rt.mode,
            grand_master: self.rt.grand_master,
            blackout: self.rt.blackout,
            active: self
                .rt
                .playbacks
                .iter()
                .filter(|p| !p.stopping)
                .map(|p| {
                    let mut playing = Vec::new();
                    p.playing(&mut playing);
                    ActiveFunction {
                        id: p.id,
                        level: f32::from(p.level) / 65535.0,
                        position: p.position(),
                        paused: p.clock.is_paused(),
                        speed: p.clock.speed(),
                        playing,
                        pending: p.has_pending(),
                        shuffle: match &p.kind {
                            PlaybackKind::Chaser(c) => c.cur.shuffle_position(),
                            _ => None,
                        },
                    }
                })
                .collect(),
            programmer: self.rt.programmer_entries.clone(),
            frame_pages: {
                // Every frame is listed, so a client never has to guess.
                let mut pages = Vec::new();
                self.show.virtual_console.for_each(&mut |w| {
                    if w.kind.page_layout().is_some() {
                        pages.push(FramePage {
                            frame: w.id,
                            page: self.frame_page(w.id),
                        });
                    }
                });
                pages
            },
            area_focus: self
                .rt
                .focus
                .iter()
                .map(|f| AreaFocus {
                    area: f.area,
                    x: f.now.x,
                    y: f.now.y,
                    zoom: f.now.zoom,
                    target_x: f.target.x,
                    target_y: f.target.y,
                    target_zoom: f.target.zoom,
                })
                .collect(),
            tempo: self.rt.music.status(),
            channels: self
                .compiled
                .universes
                .iter()
                .zip(&self.rt.raw)
                .flat_map(|(u, raw)| {
                    raw.iter().enumerate().filter_map(move |(i, c)| {
                        Some(ChannelOverride {
                            universe: *u,
                            address: u16::try_from(i + 1).unwrap_or(u16::MAX),
                            value: c.value?,
                            widget: c.by,
                            releasing: c.release.is_some(),
                        })
                    })
                })
                .collect(),
            faders: self
                .rt
                .faders
                .iter()
                .map(|f| ChannelFader {
                    widget: f.widget,
                    level: f.level,
                    tilt: f.tilt,
                    taken: f.taken,
                    releases: f.releases,
                })
                .collect(),
            palettes: self
                .rt
                .live
                .iter()
                .filter(|l| l.applied)
                .map(|l| l.widget)
                .collect(),
            effect_overrides: self.rt.overrides.clone(),
            pattern_selection: self.rt.pattern_selection.clone(),
        }
    }

    pub fn snapshot(&self) -> RuntimeSnapshot {
        RuntimeSnapshot {
            seq: self.seq,
            state: self.runtime_state(),
            undo_depth: u32::try_from(self.undo.len()).unwrap_or(u32::MAX),
            redo_depth: u32::try_from(self.redo.len()).unwrap_or(u32::MAX),
            warnings: self.compiled.warnings.clone(),
        }
    }

    fn publish_snapshot(&mut self) {
        self.seq += 1;
        let snap = self.snapshot();
        self.shared.snapshot.store(Arc::new(snap));
        self.dirty = false;
    }

    // ---------------------------------------------------------------- compile

    /// Drops the pages of frames that no longer exist (or are no longer
    /// paged) and clamps the rest into range.
    fn prune_frame_pages(&mut self) {
        let show = &self.show;
        self.rt.frame_pages.retain_mut(|fp| {
            let layout = show
                .virtual_console
                .find(fp.frame)
                .and_then(|w| w.kind.page_layout());
            match layout {
                Some(l) if l.pages > 1 => {
                    fp.page = fp.page.min(l.pages - 1);
                    fp.page != 0
                }
                _ => false,
            }
        });
    }

    /// Forgets the selection of a widget that is gone, or whose movement
    /// patterns no longer include the selected function (it was taken off
    /// the widget, deleted, or is no longer a movement).
    fn prune_pattern_selection(&mut self) {
        let show = &self.show;
        self.rt
            .pattern_selection
            .retain(|s| show.animation_patterns(s.widget).contains(&s.function));
    }

    fn recompile(&mut self) {
        self.prune_frame_pages();
        self.prune_pattern_selection();
        // Overrides of a function that is no longer an effect go.
        // The controls the effect lost go too.
        let show = &self.show;
        self.rt.overrides.retain_mut(|o| {
            let Some(f) = show.function(o.function) else {
                return false;
            };
            if !matches!(
                f.kind,
                FunctionKind::MovementEffect(_) | FunctionKind::MatrixEffect(_)
            ) {
                return false;
            }
            *o = o.applicable_to(&f.kind);
            true
        });
        let compiled = Arc::new(CompiledShow::build(&self.show));
        let n = compiled.channel_count();
        self.rt.base.resize(n);
        self.rt.effects.resize(n);
        self.rt.palettes.resize(n);
        self.rt.mix.resize(n);
        self.rt.programmer.resize(n);
        self.rt.preview.resize(n);
        self.rt.merged.resize(n, 0);
        self.rt.rest = rest_of(&compiled, &self.compiled, &self.rt.rest);

        // Outputs: keep existing slots for universes that still exist.
        let old: Vec<UniverseOutput> = self.shared.outputs.load().as_ref().clone();
        let mut outputs = Vec::with_capacity(compiled.universes.len());
        let mut published = Vec::with_capacity(compiled.universes.len());
        for id in &compiled.universes {
            let slot = old
                .iter()
                .find(|u| u.id == *id)
                .map(|u| u.slot.clone())
                .unwrap_or_else(|| Arc::new(FrameSlot::new()));
            outputs.push(slot.clone());
            published.push(UniverseOutput { id: *id, slot });
        }
        self.outputs = outputs;
        self.frames = vec![[0u8; UNIVERSE_SIZE]; compiled.universes.len()];
        self.shared.outputs.store(Arc::new(published));
        // Raw desk channels follow their universe id.
        let old_raw = std::mem::take(&mut self.rt.raw);
        self.rt.raw = compiled
            .universes
            .iter()
            .map(|id| {
                self.compiled
                    .universe_index(*id)
                    .and_then(|i| old_raw.get(i).copied())
                    .unwrap_or_else(raw::free_universe)
            })
            .collect();
        let old = std::mem::replace(&mut self.compiled, compiled);
        self.rebind_faders(&old);
        self.rebind_palettes(&old);
        // The focus of the areas that remain stays where it is.
        let old_focus = std::mem::take(&mut self.rt.focus);
        self.rt.focus = self
            .show
            .areas
            .iter()
            .map(|a| {
                old_focus
                    .iter()
                    .find(|f| f.area == a.id)
                    .copied()
                    .unwrap_or_else(|| FocusSlot::whole(a.id))
            })
            .collect();

        // Rebind running playbacks to the new compiled functions.
        let now = self.now_us;
        let bpm = self.rt.music.bpm();
        let playbacks = std::mem::take(&mut self.rt.playbacks);
        for mut p in playbacks {
            if p.stopping {
                continue;
            }
            let Some(cf) = self.compiled.function(p.id).cloned() else {
                continue;
            };
            let channels = &self.compiled.channels;
            let base = &self.rt.base;
            let ctx = Ctx::new(now, &self.rt.music, base, channels, &self.rt.rest);
            match (&mut p.kind, cf) {
                (PlaybackKind::Scene(s), CompiledFunction::Scene(new)) => {
                    *s = new.clone();
                    p.show_now(&mut self.rt.pool, &StepContent::Scene(new), &ctx);
                }
                (PlaybackKind::Chaser(state), CompiledFunction::Chaser(new)) => {
                    // The chaser inside the step goes on if the step still
                    // plays the same one.
                    let before = state.chaser.steps.get(state.cur.step).map(|s| s.source);
                    state.cur.rebind(&new, seed_for(p.id, now, p.order));
                    state.reserve_inner(new.max_inner_steps);
                    let step = new.steps.get(state.cur.step);
                    let content = step.map(|s| s.content.clone());
                    let keep = (before.is_some() && before == step.map(|s| s.source))
                        .then(|| state.inner_step())
                        .flatten();
                    state.chaser = new;
                    match content {
                        Some(content) => {
                            p.show_now_keeping(&mut self.rt.pool, &content, keep, &ctx)
                        }
                        None => p.instances.clear(),
                    }
                }
                (PlaybackKind::Collection(c), CompiledFunction::Collection(new)) => {
                    *c = new.clone();
                    p.show_now(&mut self.rt.pool, &StepContent::Collection(new), &ctx);
                }
                (PlaybackKind::CueList(state), CompiledFunction::CueList(new)) => {
                    p.instances.clear();
                    state.current = state.current.filter(|&c| c < new.cues.len());
                    if let Some(cue) = state.current.and_then(|c| new.cues.get(c)) {
                        let mut inst = SceneInstance::default();
                        // On the playback's own clock, which a speed change
                        // or a pause has moved away from the show's.
                        let at = p.clock.us(now);
                        inst.rebind(cue.scene.clone(), at, bpm, base, &self.rt.rest);
                        p.instances.push(inst);
                    }
                    state.list = new;
                }
                (PlaybackKind::Movement(m), CompiledFunction::Movement(new)) => *m = new,
                (PlaybackKind::Matrix(m), CompiledFunction::Matrix(new)) => *m = new,
                _ => continue,
            }
            self.rt.playbacks.push(p);
        }
        let _ = self.rebuild_programmer();
        self.rebuild_preview();
        self.shared.show.store(self.show.clone());
        self.shared.show_seq.fetch_add(1, Ordering::Relaxed);
        self.dirty = true;
    }

    fn rebuild_programmer(&mut self) -> Vec<String> {
        let mut warnings = Vec::new();
        self.rt.programmer.clear();
        for entry in &self.rt.programmer_entries {
            for (fi, head, order, len) in self.compiled.expand_target(&self.show, &entry.target) {
                self.scratch_pairs.clear();
                let value = entry.value.for_member(order, len);
                if let Err(w) = self.compiled.resolve_head(
                    &self.show,
                    fi,
                    head,
                    &value,
                    &mut self.scratch,
                    &mut self.scratch_pairs,
                ) {
                    warnings.push(w);
                }
                for &(ch, v) in &self.scratch_pairs {
                    // Inside the programmer the last value wins for every channel.
                    self.rt.programmer.write(ch as usize, Merge::Ltp, v);
                }
            }
        }
        warnings.sort();
        warnings.dedup();
        warnings
    }

    fn rebuild_preview(&mut self) {
        self.rt.preview.clear();
        if self.rt.preview_until.is_none() {
            return;
        }
        // What cannot be played is left out: the editor learns of it when the
        // values are stored.
        let (entries, _) = self.compiled.resolve_values(
            &self.show,
            &self.rt.preview_values,
            &self.rt.preview_members,
        );
        for e in entries {
            self.rt
                .preview
                .write(e.channel as usize, Merge::Ltp, e.value);
        }
    }

    fn end_preview(&mut self) {
        self.rt.preview_until = None;
        self.rt.preview.clear();
    }

    // ------------------------------------------------------------ channel faders

    /// After a recompile: a fader keeps its channels only if it still drives
    /// exactly the same ones.
    fn rebind_faders(&mut self, old: &CompiledShow) {
        fn targets(c: &CompiledShow, widget: WidgetId) -> Option<(&[FaderTarget], &[FaderTarget])> {
            c.faders
                .iter()
                .find(|f| f.widget == widget)
                .map(|f| (f.targets.as_slice(), f.tilt.as_slice()))
        }
        let compiled = &self.compiled;
        // Whatever a changed fader holds, releasing included.
        for c in self.rt.raw.iter_mut().flatten() {
            if c.by
                .is_some_and(|w| targets(compiled, w) != targets(old, w))
            {
                *c = RawChannel::FREE;
            }
        }
        let old_states = std::mem::take(&mut self.rt.faders);
        self.rt.faders = compiled
            .faders
            .iter()
            .map(|f| {
                old_states
                    .iter()
                    .find(|s| s.widget == f.widget)
                    .copied()
                    .unwrap_or_else(|| FaderState::new(f.widget))
            })
            .collect();
        self.meters = Arc::new(
            compiled
                .faders
                .iter()
                .map(|f| {
                    let level = self
                        .meters
                        .iter()
                        .find(|m| m.widget == f.widget)
                        .map_or(0.0, FaderMeter::level);
                    FaderMeter::new(f.widget, level)
                })
                .collect(),
        );
        self.shared.faders.store(self.meters.clone());
        self.sync_faders();
    }

    /// After a recompile: a palette button that changed, or can no longer be
    /// applied, is removed at once. A changed palette or group only changes
    /// its values.
    fn rebind_palettes(&mut self, old: &CompiledShow) {
        let compiled = &self.compiled;
        self.rt.live.retain(|l| {
            let new = compiled.palette_button(l.widget);
            new.is_some_and(|b| b.error.is_none())
                && new.map(|b| b.key) == old.palette_button(l.widget).map(|b| b.key)
        });
    }

    /// The fade of a palette button that can be applied.
    fn palette_fade(&self, id: WidgetId) -> Result<u64, CommandError> {
        let b = self
            .compiled
            .palette_button(id)
            .ok_or_else(|| CommandError::not_found(id))?;
        if let Some(e) = &b.error {
            return Err(CommandError::invalid(e.clone()));
        }
        Ok(b.key.fade.to_micros(self.rt.music.bpm()))
    }

    /// Applies a palette button (on top of the others), or with `toggle`
    /// removes it if it is applied.
    fn press_palette(&mut self, id: WidgetId, toggle: bool, fade_us: u64) {
        let now = self.now_us;
        match self.rt.live.iter().position(|l| l.widget == id) {
            Some(i) => {
                let Some(l) = self.rt.live.get_mut(i) else {
                    return;
                };
                if toggle && l.applied {
                    l.turn(false, now, fade_us);
                    return;
                }
                l.turn(true, now, fade_us);
                // The last one pressed wins.
                if let Some(tail) = self.rt.live.get_mut(i..) {
                    tail.rotate_left(1);
                }
            }
            None => self.rt.live.push(LivePalette {
                widget: id,
                applied: true,
                start: 0,
                since_us: now,
                fade_us,
            }),
        }
    }

    /// Removes an applied palette button with its fade.
    fn remove_palette(&mut self, id: WidgetId) {
        let fade_us = self
            .compiled
            .palette_button(id)
            .map_or(0, |b| b.key.fade.to_micros(self.rt.music.bpm()));
        let now = self.now_us;
        for l in self
            .rt
            .live
            .iter_mut()
            .filter(|l| l.widget == id && l.applied)
        {
            l.turn(false, now, fade_us);
        }
    }

    /// Brings `taken` up to date with who holds the raw channels.
    fn sync_faders(&mut self) {
        let states = &mut self.rt.faders;
        states.iter_mut().for_each(|s| s.holds = false);
        for widget in self.rt.raw.iter().flatten().filter_map(RawChannel::holder) {
            if let Some(s) = states.iter_mut().find(|s| s.widget == widget) {
                s.holds = true;
            }
        }
        for s in states {
            if s.taken && !s.holds {
                s.releases = s.releases.wrapping_add(1);
            }
            s.taken = s.holds;
        }
    }

    fn compiled_fader(&self, widget: WidgetId) -> Option<&CompiledFader> {
        self.compiled.faders.iter().find(|f| f.widget == widget)
    }

    /// A channel fader was moved: it takes its channels at `value`.
    fn move_channel_fader(&mut self, widget: WidgetId, value: f32) -> Result<(), CommandError> {
        let compiled = self.compiled.clone();
        let fader = compiled
            .faders
            .iter()
            .find(|f| f.widget == widget)
            .filter(|f| !f.targets.is_empty())
            .ok_or_else(|| CommandError::invalid("the fader is not bound to a channel"))?;
        for t in &fader.targets {
            let Some(universe) = compiled
                .universe_index(t.universe)
                .and_then(|i| self.rt.raw.get_mut(i))
            else {
                continue;
            };
            if t.fine == NO_ADDR {
                let byte = (value * 255.0).round() as u8;
                raw::take_byte(universe, t.coarse, byte, widget);
            } else {
                raw::take_pair(universe, t.coarse, t.fine, f32_to16(value), widget);
            }
        }
        if let Some(s) = self.rt.faders.iter_mut().find(|s| s.widget == widget) {
            s.level = value;
        }
        Ok(())
    }

    /// A position pad was moved: it takes the pan of its group at `x` and the
    /// tilt at `y`.
    fn move_position_pad(&mut self, widget: WidgetId, x: f32, y: f32) -> Result<(), CommandError> {
        let compiled = self.compiled.clone();
        let pad = compiled
            .faders
            .iter()
            .find(|f| f.widget == widget)
            .filter(|f| !f.targets.is_empty() && !f.tilt.is_empty())
            .ok_or_else(|| CommandError::invalid("the pad has no group with pan and tilt"))?;
        for (targets, value) in [(&pad.targets, x), (&pad.tilt, y)] {
            for t in targets {
                let Some(universe) = compiled
                    .universe_index(t.universe)
                    .and_then(|i| self.rt.raw.get_mut(i))
                else {
                    continue;
                };
                if t.fine == NO_ADDR {
                    raw::take_byte(universe, t.coarse, (value * 255.0).round() as u8, widget);
                } else {
                    raw::take_pair(universe, t.coarse, t.fine, f32_to16(value), widget);
                }
            }
        }
        if let Some(s) = self.rt.faders.iter_mut().find(|s| s.widget == widget) {
            s.level = x;
            s.tilt = y;
        }
        Ok(())
    }

    /// Releases channel faders, each in its release fade. Those an operator
    /// holds are left alone by a source of lower priority; it is told so when
    /// that leaves it nothing to release.
    fn release_faders(
        &mut self,
        source: &CommandSource,
        widgets: &[WidgetId],
    ) -> Result<(), CommandError> {
        let priority = source.priority();
        let (mut held, mut free) = (false, false);
        let bpm = self.rt.music.bpm();
        for &widget in widgets {
            if !self.rt.faders.iter().any(|s| s.widget == widget && s.taken)
                || self.protected.faders.contains(&widget)
            {
                continue;
            }
            let key = ControlKey::Widget(widget);
            if self.rt.holds.get(&key).is_some_and(|&p| p > priority) {
                held = true;
                continue;
            }
            free = true;
            let len = self
                .compiled_fader(widget)
                .map_or(0, |f| f.release_fade.to_micros(bpm));
            for universe in &mut self.rt.raw {
                raw::release(universe, widget, self.now_us, len);
            }
        }
        if held && !free {
            return Err(CommandError::Overridden);
        }
        Ok(())
    }

    /// The channel faders a release of `widget` is about: itself, or every
    /// one inside it.
    fn faders_of(&self, widget: WidgetId) -> Result<Vec<WidgetId>, CommandError> {
        let w = self
            .show
            .virtual_console
            .find(widget)
            .ok_or_else(|| CommandError::not_found(widget))?;
        if !w.holds_channels() && w.kind.page_layout().is_none() {
            return Err(CommandError::invalid(
                "the widget is not a channel fader, a position pad or a frame",
            ));
        }
        let mut out = Vec::new();
        w.for_each(&mut |w| {
            if w.holds_channels() {
                out.push(w.id);
            }
        });
        Ok(out)
    }

    fn all_faders(&self) -> Vec<WidgetId> {
        self.rt.faders.iter().map(|f| f.widget).collect()
    }

    /// What each fader that is not taken would have to catch.
    fn meter_faders(&self, now_us: u64) {
        let layers = [
            &self.rt.base,
            &self.rt.effects,
            &self.rt.palettes,
            &self.rt.programmer,
        ];
        for (fader, meter) in self.compiled.faders.iter().zip(self.meters.iter()) {
            let below = fader.underneath.map_or(0.0, |u| {
                let value = |ch: u32| {
                    self.compiled.channels.get(ch as usize).map_or(0, |lc| {
                        layer_value(lc, ch as usize, layers, &self.rt.preview, &self.rt.rest)
                    })
                };
                let mut v = value(u.channel);
                match self
                    .compiled
                    .channels
                    .get(u.channel as usize)
                    .map(|c| c.role)
                {
                    Some(Role::Color { vdim }) if vdim != NO_CHANNEL => {
                        v = scale(v, value(vdim));
                    }
                    // What goes out, as the merge gives it.
                    Some(Role::ShutterDimmer { vdim, range }) => {
                        let set = channel_set(u.channel as usize, layers, &self.rt.preview);
                        if let Some(out) = shared_dimmer(range, set, value(vdim), false) {
                            v = out;
                        }
                    }
                    _ => {}
                }
                let [high, low] = v.to_be_bytes();
                match u.bytes {
                    ChannelBytes::Both => f32::from(v) / 65535.0,
                    ChannelBytes::Coarse => f32::from(high) / 255.0,
                    ChannelBytes::Fine => f32::from(low) / 255.0,
                }
            });
            meter.set(self.releasing_level(fader, now_us, below).unwrap_or(below));
        }
    }

    /// Where a fader being released is on its way to `below`.
    fn releasing_level(&self, fader: &CompiledFader, now_us: u64, below: f32) -> Option<f32> {
        let t = fader.targets.first()?;
        let universe = self.rt.raw.get(self.compiled.universe_index(t.universe)?)?;
        let byte = |a: u16| universe.get(usize::from(a));
        let high = byte(t.coarse).filter(|c| c.by == Some(fader.widget))?;
        let release = high.release?;
        let held = match byte(t.fine) {
            Some(fine) => {
                f32::from(u16::from_be_bytes([high.value?, fine.value.unwrap_or(0)])) / 65535.0
            }
            None => f32::from(high.value?) / 255.0,
        };
        Some(held + (below - held) * release.progress(now_us))
    }

    // --------------------------------------------------------------- commands

    fn control_key(cmd: &Command) -> Option<ControlKey> {
        Some(match cmd {
            Command::SetGrandMaster { .. } => ControlKey::GrandMaster,
            Command::SetBlackout { .. } | Command::ToggleBlackout => ControlKey::Blackout,
            Command::SetAreaFocus { area, .. } | Command::ResetAreaFocus { area, .. } => {
                ControlKey::AreaFocus(*area)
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
            | Command::StepFunction { id, .. }
            | Command::ChaserGoTo { id, .. } => ControlKey::Function(*id),
            Command::SelectAnimationPattern { function, .. } => ControlKey::Function(*function),
            Command::SetAnimationFrame { widget: id, .. }
            | Command::WidgetPress { id }
            | Command::WidgetRelease { id }
            | Command::WidgetSetValue { id, .. }
            | Command::WidgetSetPosition { id, .. } => ControlKey::Widget(*id),
            _ => return None,
        })
    }

    /// The focus a widget command moves, when the widget is bound to an area.
    fn focus_key(&self, cmd: &Command) -> Option<ControlKey> {
        let id = match cmd {
            Command::WidgetPress { id }
            | Command::WidgetSetValue { id, .. }
            | Command::WidgetSetPosition { id, .. } => *id,
            _ => return None,
        };
        let area = self.show.virtual_console.find(id)?.props.area?;
        Some(ControlKey::AreaFocus(area))
    }

    /// Applies a command at time `now_us`. Never panics; invalid commands
    /// return a typed error and leave the state unchanged.
    pub fn apply(&mut self, now_us: u64, env: CommandEnvelope) -> CommandResult {
        self.now_us = self.now_us.max(now_us);
        // A preview is no part of the state clients see or a restart restores.
        let preview = matches!(
            env.command,
            Command::SetPreview { .. } | Command::ClearPreview
        );
        // Time reports come many times a second and mostly change nothing a
        // client sees: publish only when they do.
        let tempo = matches!(
            env.command,
            Command::ClockPulse { .. } | Command::LinkTempo { .. } | Command::Os2lBeat { .. }
        )
        .then(|| self.rt.music.status());
        let result = self.apply_inner(&env.source, env.command);
        // Whatever the command did to the raw channels, even if it failed.
        self.sync_faders();
        let changed = tempo.is_none_or(|before| before != self.rt.music.status());
        if result.is_ok() && !preview && changed {
            self.dirty = true;
        }
        CommandResult {
            id: env.id,
            source: env.source,
            result,
        }
    }

    fn apply_inner(
        &mut self,
        source: &CommandSource,
        cmd: Command,
    ) -> Result<CommandOutcome, CommandError> {
        // Source priority: an operator holding a control beats automation.
        // A focus widget also holds the focus it moves, so automation cannot
        // take it back from an operator who is using the pad.
        let keys = [Self::control_key(&cmd), self.focus_key(&cmd)];
        let prio = source.priority();
        for key in keys.iter().flatten() {
            if let Some(&held) = self.rt.holds.get(key) {
                if held > prio {
                    return Err(CommandError::Overridden);
                }
            }
        }
        if source.is_operator() {
            for key in keys.into_iter().flatten() {
                self.rt.holds.insert(key, prio);
            }
        }
        if cmd.is_edit() && self.rt.mode == OperatingMode::Show {
            return Err(CommandError::ShowModeLocked);
        }
        let warnings = if cmd.is_edit() {
            self.apply_edit(cmd)?
        } else {
            self.apply_runtime(source, cmd)?
        };
        Ok(CommandOutcome {
            warnings,
            show_seq: self.shared.show_seq.load(Ordering::Relaxed),
        })
    }

    /// Where the focus of `area` is going (or is).
    fn focus_target(&self, area: AreaId) -> Result<Focus, CommandError> {
        self.rt
            .focus
            .iter()
            .find(|f| f.area == area)
            .map(|f| f.target)
            .ok_or_else(|| CommandError::not_found(area))
    }

    /// Moves the focus of `area` to `target`, gliding in `glide`.
    fn go_to_focus(
        &mut self,
        area: AreaId,
        target: Focus,
        glide: TimeValue,
    ) -> Result<(), CommandError> {
        let glide_us = glide.to_micros(self.rt.music.bpm());
        let now = self.now_us;
        let slot = self
            .rt
            .focus
            .iter_mut()
            .find(|f| f.area == area)
            .ok_or_else(|| CommandError::not_found(area))?;
        slot.go_to(target, now, glide_us);
        self.dirty = true;
        Ok(())
    }

    /// Where the first moving head of a fixture points now, in the frame of
    /// the scenes (before the orientation): what the lights get on their
    /// pan and tilt channels. `None` for each axis the fixture does not
    /// move.
    fn aimed_at(&self, fixture: FixtureId) -> Option<(Option<f32>, Option<f32>)> {
        let cf = self.compiled.fixtures.iter().find(|f| f.id == fixture)?;
        let phys = &cf.profile.physical;
        let channel_degrees = |head: u16, attribute: Attribute, range: f32| -> Option<f32> {
            if range <= 0.0 {
                return None;
            }
            let (slot, _) = cf.profile.find(head, attribute)?;
            let lc = self
                .compiled
                .channels
                .get(cf.first_channel.saturating_add(u32::from(slot)) as usize)?;
            let frame = self.frames.get(usize::from(lc.universe))?;
            let coarse = u16::from(*frame.get(usize::from(lc.coarse))?);
            let v = if lc.fine == NO_ADDR {
                coarse * 257
            } else {
                (coarse << 8) | u16::from(*frame.get(usize::from(lc.fine))?)
            };
            Some(dmx16_to_degrees(v, range))
        };
        let head = u16::try_from((0..cf.heads.len().max(1)).find(|&h| {
            let h = u16::try_from(h).unwrap_or(0);
            cf.profile.find(h, Attribute::Pan).is_some()
                || cf.profile.find(h, Attribute::Tilt).is_some()
        })?)
        .ok()?;
        let pan = channel_degrees(head, Attribute::Pan, phys.pan_max_deg);
        let tilt = channel_degrees(head, Attribute::Tilt, phys.tilt_max_deg);
        let (p, t) = unorient_pan_tilt(cf.orientation, pan.unwrap_or(0.0), tilt.unwrap_or(0.0));
        // With swapped axes the pan channel carries the tilt of the show.
        Some(if cf.orientation.swap_pan_tilt {
            (tilt.map(|_| p), pan.map(|_| t))
        } else {
            (pan.map(|_| p), tilt.map(|_| t))
        })
    }

    fn commit(&mut self, new_show: Show) {
        let old = std::mem::replace(&mut self.show, Arc::new(new_show));
        self.undo.push(old);
        if self.undo.len() > self.config.undo_limit {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.recompile();
    }

    /// The functions playing now (SPEC §8.5 freezes them and what they use).
    pub fn active_functions(&self) -> Vec<FunctionId> {
        let mut ids: Vec<FunctionId> = self.rt.playbacks.iter().map(|p| p.id).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Replays the edits of a sandbox as one undo step, all or nothing
    /// (SPEC §8.5). Refused, naming them, while what the edits change is
    /// playing: the commit never changes what is on stage.
    fn commit_sandbox(&mut self, commands: Vec<Command>) -> EditResult {
        let active = self.active_functions();
        let blocked = crate::sandbox::commit_blockers(&self.show, &active, &commands);
        if !blocked.is_empty() {
            let functions = blocked
                .iter()
                .map(|id| {
                    self.show
                        .function(*id)
                        .map_or_else(|| format!("function {}", id.0), |f| f.name.clone())
                })
                .collect();
            return Err(CommandError::SandboxBlocked { functions });
        }
        let fixtures =
            crate::sandbox::fixture_blockers(&self.show, &self.runtime_state(), &commands);
        if !fixtures.is_empty() {
            return Err(CommandError::SandboxBlocked {
                functions: fixtures,
            });
        }
        // One mutable show, cloned once: every command validates against the
        // result of the previous ones, with no recompile in between. The live
        // runtime is touched once, and only if the whole replay succeeds.
        // The widget helpers read the compiled fixtures: after an edit of the
        // patch the batch is compiled again for them (once per patch edit,
        // never for the others).
        self.batch = Some((*self.show).clone());
        self.batch_compiled = None;
        let mut warnings = Vec::new();
        let mut failed = None;
        for cmd in commands {
            // Only plain edits travel: no undo, no loading, no hand-over.
            let plain = cmd.is_edit()
                && !matches!(
                    cmd,
                    Command::Undo | Command::Redo | Command::LoadShow { .. }
                );
            let patch = matches!(
                cmd,
                Command::PatchFixture { .. }
                    | Command::UnpatchFixture { .. }
                    | Command::ReaddressFixtures { .. }
                    | Command::UnpatchFixtures { .. }
                    | Command::ImportDefinition { .. }
            );
            let r = if plain {
                self.apply_edit(cmd)
            } else {
                Err(CommandError::invalid("not an edit a sandbox can commit"))
            };
            if patch && r.is_ok() {
                self.batch_compiled = self
                    .batch
                    .as_ref()
                    .map(|b| Arc::new(CompiledShow::build(b)));
            }
            match r {
                Ok(w) => warnings.extend(w),
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        let result = self.batch.take();
        self.batch_compiled = None;
        if let Some(e) = failed {
            return Err(e);
        }
        let Some(result) = result else {
            return Ok(warnings);
        };
        if result == *self.show {
            return Ok(warnings);
        }
        let blocked = self.runtime_blockers(&result);
        if !blocked.is_empty() {
            return Err(CommandError::SandboxBlocked { functions: blocked });
        }
        // One step, one recompile, for the whole replay.
        self.commit(result);
        Ok(warnings)
    }

    /// What the live runtime holds that the commit of `new` would change at
    /// once: console widgets that hold raw channels, a palette applied, a
    /// fader taken, or a widget bound to a function that plays (SPEC §8.5:
    /// the commit never changes what is on stage). Named for the message.
    fn runtime_blockers(&self, new: &Show) -> Vec<String> {
        let compiled = CompiledShow::build(new);
        let old = &self.compiled;
        let mut widgets: Vec<WidgetId> = Vec::new();
        let fader_targets = |c: &CompiledShow, w: WidgetId| {
            c.faders
                .iter()
                .find(|f| f.widget == w)
                .map(|f| (f.targets.clone(), f.tilt.clone()))
        };
        for c in self.rt.raw.iter().flatten() {
            if let Some(w) = c.by {
                if fader_targets(&compiled, w) != fader_targets(old, w) {
                    widgets.push(w);
                }
            }
        }
        for f in self.rt.faders.iter().filter(|f| f.taken) {
            if fader_targets(&compiled, f.widget) != fader_targets(old, f.widget) {
                widgets.push(f.widget);
            }
        }
        for l in &self.rt.live {
            let n = compiled.palette_button(l.widget);
            let ok = n.is_some_and(|b| b.error.is_none())
                && n.map(|b| b.key) == old.palette_button(l.widget).map(|b| b.key);
            if !ok {
                widgets.push(l.widget);
            }
        }
        // A widget bound to a function that plays (or, for an animation
        // widget, with a pattern that plays) must stay as it is.
        let active = self.active_functions();
        let mut bound = Vec::new();
        self.show.virtual_console.for_each(&mut |w| {
            let patterns = w.patterns();
            if w.bound_function().is_some_and(|f| active.contains(&f))
                || patterns.iter().any(|f| active.contains(f))
            {
                bound.push((w.id, w.bound_function(), patterns));
            }
        });
        for (id, function, patterns) in bound {
            let mut same = false;
            new.virtual_console.for_each(&mut |w| {
                if w.id == id && w.bound_function() == function && w.patterns() == patterns {
                    same = true;
                }
            });
            if !same {
                widgets.push(id);
            }
        }
        widgets.sort_unstable();
        widgets.dedup();
        widgets
            .into_iter()
            .map(|id| {
                let mut label = String::new();
                self.show.virtual_console.for_each(&mut |w| {
                    if w.id == id {
                        label = w.props.label.clone();
                    }
                });
                format!("console widget {} ({label})", id.0)
            })
            .collect()
    }

    fn edit(&mut self, f: impl FnOnce(&mut Show) -> EditResult) -> EditResult {
        if let Some(batch) = self.batch.as_mut() {
            return f(batch);
        }
        let mut s = (*self.show).clone();
        let warnings = f(&mut s)?;
        let before = Arc::clone(&self.compiled);
        self.commit(s);
        // Only what the edit brings: warnings already standing stay listed in
        // the snapshot without being reported again at every change.
        let mut all = warnings;
        all.extend(
            self.compiled
                .warnings
                .iter()
                .filter(|w| !before.warnings.contains(w))
                .take(20)
                .cloned(),
        );
        Ok(all)
    }

    fn apply_edit(&mut self, cmd: Command) -> EditResult {
        match cmd {
            Command::Undo => {
                let prev = self.undo.pop().ok_or(CommandError::NothingToUndo)?;
                let cur = std::mem::replace(&mut self.show, prev);
                self.redo.push(cur);
                self.recompile();
                Ok(Vec::new())
            }
            Command::Redo => {
                let next = self.redo.pop().ok_or(CommandError::NothingToUndo)?;
                let cur = std::mem::replace(&mut self.show, next);
                self.undo.push(cur);
                self.recompile();
                Ok(Vec::new())
            }
            Command::LoadShow { show } => {
                let mut show = *show;
                show.schema_version = klight_model::SCHEMA_VERSION;
                let r = self.edit(|s| {
                    *s = show;
                    // A file is loaded as it is, but widgets on a page their
                    // frame does not have can never be shown: say so.
                    let mut warnings: Vec<String> = s
                        .virtual_console
                        .widgets_beyond_pages()
                        .iter()
                        .map(|w| {
                            format!(
                                "console widget {} is on page {}, which its frame does not have",
                                w.id.0,
                                u32::from(w.props.page) + 1
                            )
                        })
                        .collect();
                    warnings.extend(s.virtual_console.bad_speed_buttons().iter().map(|w| {
                        format!(
                            "console widget {}: speed x{} is out of range (1/16 to 16)",
                            w.id.0, w.props.speed
                        )
                    }));
                    warnings.extend(s.drop_refused_mappings());
                    let patched: Vec<FixtureId> = s.fixtures.iter().map(|f| f.id).collect();
                    warnings.extend(s.stage.sanitize(|f| patched.contains(&f)));
                    Ok(warnings)
                });
                self.rt.frame_pages.clear();
                if r.is_ok() {
                    self.rt.overrides.clear();
                    self.rt.pattern_selection.clear();
                }
                // Loading a show takes nothing: what the faders held is free
                // (the channels of the Simple Desk stay).
                if r.is_ok() {
                    for c in self.rt.raw.iter_mut().flatten() {
                        if c.by.is_some() {
                            *c = RawChannel::FREE;
                        }
                    }
                    self.rt.faders.iter_mut().for_each(|f| {
                        f.level = 0.0;
                        f.tilt = 0.0;
                    });
                }
                r
            }
            Command::SetShowName { name } => self.edit(|s| {
                s.name = name;
                Ok(Vec::new())
            }),
            Command::SetShowSettings { settings } => {
                if settings.tick_hz == 0 || settings.tick_hz > 1000 {
                    return Err(CommandError::invalid("tick_hz must be in 1..=1000"));
                }
                self.edit(|s| {
                    s.settings = settings;
                    Ok(Vec::new())
                })
            }
            Command::AddUniverse { universe } => self.edit(|s| {
                if s.universe(universe.id).is_some() {
                    return Err(CommandError::invalid(format!(
                        "universe {} already exists",
                        universe.id.0
                    )));
                }
                check_output(s, universe.id, universe.output.as_ref())?;
                s.universes.push(universe);
                Ok(Vec::new())
            }),
            Command::RemoveUniverse { id } => self.edit(|s| {
                if s.universe(id).is_none() {
                    return Err(CommandError::not_found(id));
                }
                // Its fixtures go with it (undo restores both).
                let removed: Vec<FixtureId> = s
                    .fixtures
                    .iter()
                    .filter(|f| f.universe == id)
                    .map(|f| f.id)
                    .collect();
                s.fixtures.retain(|f| f.universe != id);
                unbind(&mut s.virtual_console.widgets, &|b| match *b {
                    ChannelBinding::FixtureChannel { fixture, .. } => removed.contains(&fixture),
                    ChannelBinding::Raw { universe, .. } => universe == id,
                    ChannelBinding::GroupChannel { .. } => false,
                });
                leave_scenes(s, |t| match t {
                    Target::Fixture { id } => removed.contains(id),
                    _ => false,
                });
                for g in &mut s.groups {
                    g.members.retain(|m| !removed.contains(&m.fixture));
                }
                for p in &mut s.palettes {
                    p.per_fixture.retain(|e| !removed.contains(&e.fixture));
                }
                s.stage.unplace(&removed);
                s.universes.retain(|u| u.id != id);
                Ok(if removed.is_empty() {
                    Vec::new()
                } else {
                    vec![format!(
                        "removed {} fixtures patched in universe {}",
                        removed.len(),
                        id.0
                    )]
                })
            }),
            Command::RenameUniverse { id, name } => self.edit(|s| {
                let name = name.trim().to_owned();
                if name.is_empty() {
                    return Err(CommandError::invalid("name cannot be empty"));
                }
                let u = s
                    .universes
                    .iter_mut()
                    .find(|u| u.id == id)
                    .ok_or_else(|| CommandError::not_found(id))?;
                u.name = name;
                Ok(Vec::new())
            }),
            Command::SetUniverseOutput { id, output } => self.edit(|s| {
                check_output(s, id, output.as_ref())?;
                let u = s
                    .universes
                    .iter_mut()
                    .find(|u| u.id == id)
                    .ok_or_else(|| CommandError::not_found(id))?;
                u.output = output;
                Ok(Vec::new())
            }),
            Command::ImportDefinition { definition } => self.edit(|s| {
                if definition.modes.is_empty() || definition.channels.is_empty() {
                    return Err(CommandError::invalid(
                        "definition without modes or channels",
                    ));
                }
                let key = definition.key();
                // Embedded copy: replace an older one with the same key.
                s.definitions.retain(|d| d.key() != key);
                s.definitions.push(*definition);
                Ok(Vec::new())
            }),
            Command::PatchFixture { mut fixture, force } => self.edit(|s| {
                // Names are unique: a taken one gets the next free number.
                let fallback = s
                    .definition(&fixture.definition)
                    .map_or_else(|| "Fixture".to_owned(), |d| d.model.clone());
                let name = validate::unique_fixture_name(s, &fixture.name, fixture.id, &fallback);
                let renamed = (name != fixture.name.trim() && !fixture.name.trim().is_empty())
                    .then(|| {
                        format!(
                            "name \"{}\" already in use: renamed to \"{name}\"",
                            fixture.name.trim()
                        )
                    });
                fixture.name = name;
                let fp = validate::check_fixture(s, &fixture)
                    .map_err(|error| CommandError::Patch { error })?;
                let conflicts = validate::conflicts_for(s, &fixture, fp);
                let mut warnings = Vec::new();
                if !conflicts.is_empty() {
                    if !force {
                        return Err(CommandError::AddressConflicts { conflicts });
                    }
                    for c in &conflicts {
                        warnings.push(
                            PatchError::Conflict {
                                first: c.first,
                                second: c.second,
                                address: c.address,
                            }
                            .to_string(),
                        );
                    }
                }
                match s.fixtures.iter_mut().find(|f| f.id == fixture.id) {
                    Some(existing) => *existing = fixture,
                    None => s.fixtures.push(fixture),
                }
                warnings.extend(renamed);
                Ok(warnings)
            }),
            Command::UnpatchFixture { id } => self.edit(|s| unpatch(s, &[id])),
            Command::UnpatchFixtures { ids } => self.edit(|s| unpatch(s, &ids)),
            Command::ReaddressFixtures { moves } => self.edit(|s| {
                klight_model::readdress::check(s, &moves)
                    .map_err(|e| CommandError::invalid(e.to_string()))?;
                for m in &moves {
                    if let Some(f) = s.fixtures.iter_mut().find(|f| f.id == m.fixture) {
                        f.address = m.address;
                    }
                }
                Ok(Vec::new())
            }),
            Command::SetGroup { group } => self.edit(|s| {
                let mut warnings = Vec::new();
                for m in &group.members {
                    if s.fixture(m.fixture).is_none() {
                        warnings.push(format!("group member {} is not patched", m.fixture.0));
                    }
                }
                match s.groups.iter_mut().find(|g| g.id == group.id) {
                    Some(g) => *g = group,
                    None => s.groups.push(group),
                }
                Ok(warnings)
            }),
            Command::RemoveGroup { id } => self.edit(|s| {
                if s.group(id).is_none() {
                    return Err(CommandError::not_found(id));
                }
                // An effect or a palette button is nothing without its group:
                // the user deletes or changes it first.
                let effects: Vec<String> = s
                    .functions
                    .iter()
                    .filter(|f| match &f.kind {
                        FunctionKind::MovementEffect(m) => m.group == id,
                        FunctionKind::MatrixEffect(m) => m.group == id,
                        _ => false,
                    })
                    .map(|f| format!("\"{}\"", f.name))
                    .collect();
                if !effects.is_empty() {
                    return Err(CommandError::invalid(format!(
                        "the group is used by the effects {}",
                        effects.join(", ")
                    )));
                }
                let mut widgets = Vec::new();
                s.virtual_console.for_each(&mut |w| {
                    if w.props.group == Some(id) && is_palette_button(w) {
                        widgets.push(format!("{} ({})", w.id.0, w.props.label));
                    }
                });
                if !widgets.is_empty() {
                    return Err(CommandError::invalid(format!(
                        "the group is used by the console buttons {}",
                        widgets.join(", ")
                    )));
                }
                // Before the group goes: its fixtures are looked up in it.
                leave_scenes_group(s, id);
                s.groups.retain(|g| g.id != id);
                unbind(&mut s.virtual_console.widgets, &|b| {
                    matches!(*b, ChannelBinding::GroupChannel { group, .. } if group == id)
                });
                // A widget that is no longer a palette button may still name
                // the group it had (the editor hides it): it goes too.
                forget_group(&mut s.virtual_console.widgets, id);
                Ok(Vec::new())
            }),
            Command::SetStageSize { width_m, depth_m } => self.edit(|s| {
                klight_model::stage::check_size(width_m, depth_m)
                    .map_err(|e| CommandError::invalid(e.to_string()))?;
                s.stage.width_m = width_m;
                s.stage.depth_m = depth_m;
                Ok(Vec::new())
            }),
            Command::PlaceFixtures { placements } => self.edit(|s| {
                let patched: Vec<FixtureId> = s.fixtures.iter().map(|f| f.id).collect();
                s.stage
                    .place(&placements, |f| patched.contains(&f))
                    .map_err(|e| CommandError::invalid(e.to_string()))?;
                Ok(Vec::new())
            }),
            Command::UnplaceFixtures { fixtures } => self.edit(|s| {
                s.stage.unplace(&fixtures);
                Ok(Vec::new())
            }),
            Command::AddArea { name } => self.edit(|s| {
                let name = name.trim().to_owned();
                if name.is_empty() {
                    return Err(CommandError::invalid("an area needs a name"));
                }
                let id = s.next_area_id();
                s.areas.push(Area { id, name });
                Ok(Vec::new())
            }),
            Command::RenameArea { area, name } => self.edit(|s| {
                let name = name.trim().to_owned();
                if name.is_empty() {
                    return Err(CommandError::invalid("an area needs a name"));
                }
                let a = s
                    .areas
                    .iter_mut()
                    .find(|a| a.id == area)
                    .ok_or_else(|| CommandError::not_found(area))?;
                a.name = name;
                Ok(Vec::new())
            }),
            Command::DeleteArea { area } => self.edit(|s| {
                if s.area(area).is_none() {
                    return Err(CommandError::not_found(area));
                }
                let users: Vec<String> = s
                    .functions
                    .iter()
                    .filter(|f| matches!(&f.kind, FunctionKind::MovementEffect(m) if m.area == Some(area)))
                    .map(|f| format!("\"{}\"", f.name))
                    .collect();
                if !users.is_empty() {
                    return Err(CommandError::invalid(format!(
                        "the area is used by the movements {}",
                        users.join(", ")
                    )));
                }
                let mut widgets = Vec::new();
                s.virtual_console.for_each(&mut |w| {
                    if w.props.area == Some(area) {
                        widgets.push(format!("{} ({})", w.id.0, w.props.label));
                    }
                });
                if !widgets.is_empty() {
                    return Err(CommandError::invalid(format!(
                        "the area is used by the console widgets {}",
                        widgets.join(", ")
                    )));
                }
                s.areas.retain(|a| a.id != area);
                for f in &mut s.fixtures {
                    f.areas.retain(|e| e.area != area);
                }
                Ok(Vec::new())
            }),
            Command::SetAreaCalibration {
                fixture,
                area,
                calibration,
            } => self.edit(|s| {
                if s.area(area).is_none() {
                    return Err(CommandError::not_found(area));
                }
                if calibration.is_some_and(|c| !c.is_valid()) {
                    return Err(CommandError::Patch {
                        error: PatchError::InvalidAreaCalibration,
                    });
                }
                let f = s
                    .fixtures
                    .iter_mut()
                    .find(|f| f.id == fixture)
                    .ok_or_else(|| CommandError::not_found(fixture))?;
                f.areas.retain(|e| e.area != area);
                if let Some(calibration) = calibration {
                    f.areas.push(FixtureArea { area, calibration });
                }
                Ok(Vec::new())
            }),
            Command::CalibrateAreaEdge {
                fixtures,
                area,
                edge,
            } => {
                // Where the lights point now, before the edit closure. An
                // edit clears the frames until the next tick: draw them again.
                // Safe at the same `now_us`: it renders the state as it is,
                // and a tick at an instant already ticked advances nothing
                // that the next tick would not advance (playbacks, preview
                // end and focus glides are functions of the time).
                self.tick(self.now_us);
                let aimed: Vec<(FixtureId, Option<Aim>)> = fixtures
                    .iter()
                    .map(|&id| (id, self.aimed_at(id)))
                    .collect();
                self.edit(|s| {
                    if s.area(area).is_none() {
                        return Err(CommandError::not_found(area));
                    }
                    let mut warnings = Vec::new();
                    let mut done = 0;
                    for (id, at) in aimed {
                        let f = s
                            .fixtures
                            .iter_mut()
                            .find(|f| f.id == id)
                            .ok_or_else(|| CommandError::not_found(id))?;
                        let (value, other_axis) = match (at, edge) {
                            (Some((pan, tilt)), AreaEdge::Left | AreaEdge::Right) => (pan, tilt),
                            (Some((pan, tilt)), AreaEdge::Bottom | AreaEdge::Top) => (tilt, pan),
                            (None, _) => (None, None),
                        };
                        let Some(value) = value else {
                            warnings.push(format!("{} does not move on that axis", f.name));
                            continue;
                        };
                        let previous = f.area(area).copied();
                        let calibration = AreaCalibration::with_edge(previous, edge, value, other_axis);
                        f.areas.retain(|e| e.area != area);
                        f.areas.push(FixtureArea { area, calibration });
                        done += 1;
                    }
                    if done == 0 {
                        return Err(CommandError::invalid(
                            "none of the fixtures moves on that axis",
                        ));
                    }
                    Ok(warnings)
                })
            }
            Command::SetPalette { palette } => {
                check_palette(&palette)?;
                self.edit(|s| {
                    match s.palettes.iter_mut().find(|p| p.id == palette.id) {
                        Some(p) => *p = palette,
                        None => s.palettes.push(palette),
                    }
                    Ok(Vec::new())
                })
            }
            Command::RemovePalette { id } => self.edit(|s| {
                if s.palette(id).is_none() {
                    return Err(CommandError::not_found(id));
                }
                s.palettes.retain(|p| p.id != id);
                Ok(Vec::new())
            }),
            Command::SetFunction { function } => {
                check_function(&function)?;
                self.edit(|s| {
                    if let FunctionKind::Chaser(c) = &function.kind {
                        if let Some(why) = s.chaser_steps_error(function.id, c) {
                            return Err(CommandError::invalid(why));
                        }
                    }
                    if let FunctionKind::MovementEffect(m) = &function.kind {
                        if let Some(area) = m.area {
                            if m.relative {
                                return Err(CommandError::invalid(
                                    "a movement on an area cannot also be relative to the scenes",
                                ));
                            }
                            if s.area(area).is_none() {
                                return Err(CommandError::not_found(area));
                            }
                        }
                    }
                    if let Some(fid) = function.folder {
                        let folder = s.folder(fid).ok_or_else(|| CommandError::not_found(fid))?;
                        if folder.category != function.kind.category() {
                            return Err(CommandError::invalid(format!(
                                "folder \"{}\" holds {:?} functions",
                                folder.name, folder.category
                            )));
                        }
                    }
                    match s.functions.iter_mut().find(|f| f.id == function.id) {
                        Some(f) => *f = function,
                        None => s.functions.push(function),
                    }
                    Ok(Vec::new())
                })
            }
            Command::SetFunctionFolder { mut folder } => self.edit(|s| {
                folder.name = folder.name.trim().to_owned();
                if folder.name.is_empty() {
                    return Err(CommandError::invalid("folder name cannot be empty"));
                }
                if let Some(parent) = folder.parent {
                    let p = s
                        .folder(parent)
                        .ok_or_else(|| CommandError::not_found(parent))?;
                    if p.category != folder.category {
                        return Err(CommandError::invalid(
                            "parent folder holds another type of function",
                        ));
                    }
                    // Walk up from the new parent: reaching the folder itself is a loop.
                    let mut cursor = Some(parent);
                    let mut steps = 0usize;
                    while let Some(c) = cursor {
                        if c == folder.id || steps > s.function_folders.len() {
                            return Err(CommandError::invalid(
                                "a folder cannot be moved inside itself",
                            ));
                        }
                        cursor = s.folder(c).and_then(|f| f.parent);
                        steps += 1;
                    }
                }
                if let Some(existing) = s.folder(folder.id) {
                    let has_content = s.functions.iter().any(|f| f.folder == Some(folder.id))
                        || s.function_folders
                            .iter()
                            .any(|f| f.parent == Some(folder.id));
                    if existing.category != folder.category && has_content {
                        return Err(CommandError::invalid(
                            "cannot change the type of a folder that is not empty",
                        ));
                    }
                }
                match s.function_folders.iter_mut().find(|f| f.id == folder.id) {
                    Some(f) => *f = folder,
                    None => s.function_folders.push(folder),
                }
                Ok(Vec::new())
            }),
            Command::RemoveFunctionFolder { id } => self.edit(|s| {
                let parent = s
                    .folder(id)
                    .ok_or_else(|| CommandError::not_found(id))?
                    .parent;
                for f in &mut s.functions {
                    if f.folder == Some(id) {
                        f.folder = parent;
                    }
                }
                for f in &mut s.function_folders {
                    if f.parent == Some(id) {
                        f.parent = parent;
                    }
                }
                s.function_folders.retain(|f| f.id != id);
                Ok(Vec::new())
            }),
            Command::RemoveFunction { id } => self.edit(|s| {
                if s.function(id).is_none() {
                    return Err(CommandError::not_found(id));
                }
                s.functions.retain(|f| f.id != id);
                Ok(Vec::new())
            }),
            Command::RemoveFunctions { ids } => self.edit(|s| {
                check_functions(s, &ids)?;
                s.functions.retain(|f| !ids.contains(&f.id));
                Ok(Vec::new())
            }),
            Command::MoveFunctions { ids, folder } => self.edit(|s| {
                check_functions(s, &ids)?;
                if let Some(fid) = folder {
                    let target = s.folder(fid).ok_or_else(|| CommandError::not_found(fid))?;
                    let category = target.category;
                    if let Some(f) = s
                        .functions
                        .iter()
                        .find(|f| ids.contains(&f.id) && f.kind.category() != category)
                    {
                        return Err(CommandError::invalid(format!(
                            "folder \"{}\" holds {category:?} functions, not \"{}\"",
                            target.name, f.name
                        )));
                    }
                }
                for f in &mut s.functions {
                    if ids.contains(&f.id) {
                        f.folder = folder;
                    }
                }
                Ok(Vec::new())
            }),
            Command::AddFaderBank {
                parent,
                page,
                x,
                y,
                pages,
                count,
                width,
                height,
                mode,
                binding,
            } => {
                let compiled = self.edit_compiled();
                self.edit(|s| {
                    check_parent_page(s, parent, page)?;
                    let before = s.virtual_console.ids();
                    let last = before.last().map_or(0, |id| id.0);
                    let bank = faders::fader_bank(
                        s,
                        &compiled,
                        &faders::Bank {
                            x,
                            y,
                            page,
                            pages,
                            count,
                            width,
                            height,
                            mode,
                            binding: &binding,
                        },
                        last.saturating_add(1),
                    )
                    .map_err(CommandError::invalid)?;
                    match parent {
                        None => s.virtual_console.widgets.push(bank),
                        Some(parent) => {
                            find_mut(&mut s.virtual_console.widgets, parent)
                                .ok_or_else(|| CommandError::not_found(parent))?
                                .children
                                .push(bank);
                        }
                    }
                    s.drop_stale_mappings(&before);
                    Ok(Vec::new())
                })
            }
            Command::AddWidgets {
                parent,
                page,
                x,
                y,
                widgets,
            } => {
                let compiled = self.edit_compiled();
                self.edit(|s| {
                    add_widgets(s, &compiled, parent, page, (x, y), widgets)?;
                    Ok(Vec::new())
                })
            }
            Command::MoveWidgets { ids, dx, dy } => {
                let plan = plan_move(self.batch.as_ref().unwrap_or(&self.show), &ids, dx, dy)?;
                // Nothing to move (against the edge): not an undo step.
                if plan.is_empty() {
                    return Ok(Vec::new());
                }
                self.edit(|s| {
                    apply_move(s, &plan);
                    Ok(Vec::new())
                })
            }
            Command::ReparentWidgets {
                ids,
                parent,
                page,
                x,
                y,
            } => {
                let compiled = self.edit_compiled();
                self.edit(|s| {
                    reparent_widgets(s, &compiled, &ids, parent, page, (x, y))?;
                    Ok(Vec::new())
                })
            }
            Command::ArrangeWidgets { ids, arrangement } => {
                let plan = plan_arrange(self.batch.as_ref().unwrap_or(&self.show), &ids, arrangement)?;
                if plan.is_empty() {
                    return Ok(Vec::new());
                }
                self.edit(|s| {
                    apply_arrange(s, &plan);
                    Ok(Vec::new())
                })
            }
            Command::DuplicateWidgets {
                ids,
                count,
                dx,
                dy,
                step,
            } => {
                let compiled = self.edit_compiled();
                self.edit(|s| {
                    duplicate_widgets(s, &compiled, &ids, count, (dx, dy), &step)?;
                    Ok(Vec::new())
                })
            }
            Command::SetVirtualConsole { mut console } => {
                let compiled = self.edit_compiled();
                self.edit(|s| {
                    check_console(s, &compiled, &console)?;
                    // Against the console it replaces, still in the show.
                    faders::name_faders(s, &compiled, &mut console);
                    let before = s.virtual_console.ids();
                    s.virtual_console = console;
                    s.drop_stale_mappings(&before);
                    Ok(Vec::new())
                })
            }
            Command::SetInputDevices { devices } => self.edit(|s| {
                s.input_devices = devices;
                Ok(Vec::new())
            }),
            Command::SetInputMappings { mappings } => self.edit(|s| {
                if let Some(why) = mappings.iter().find_map(|m| m.message.refusal()) {
                    return Err(CommandError::invalid(why));
                }
                s.input_mappings = mappings;
                Ok(Vec::new())
            }),
            Command::StoreProgrammerAsScene { id, name } => {
                if self.rt.programmer_entries.is_empty() {
                    return Err(CommandError::invalid("programmer is empty"));
                }
                let values: Vec<SceneValue> = self
                    .rt
                    .programmer_entries
                    .iter()
                    .filter(|e| !e.value.targets_service_channel())
                    .map(|e| SceneValue {
                        target: e.target,
                        value: ValueSource::Explicit {
                            value: e.value.clone(),
                        },
                    })
                    .collect();
                self.edit(|s| {
                    let id = id.unwrap_or_else(|| s.next_function_id());
                    // Overwriting a scene keeps it in its folder.
                    let folder = s.function(id).and_then(|f| f.folder);
                    let lights: Vec<Target> = values.iter().map(|v| v.target).collect();
                    let scene = Scene {
                        values,
                        ..Scene::default()
                    };
                    let function = Function {
                        id,
                        name,
                        kind: FunctionKind::Scene(add_scene_members(s, &scene, &lights)),
                        folder,
                    };
                    match s.functions.iter_mut().find(|f| f.id == id) {
                        Some(f) => *f = function,
                        None => s.functions.push(function),
                    }
                    Ok(Vec::new())
                })
            }
            Command::StoreProgrammerInPalette { id, name, kind } => {
                let entries = self.rt.programmer_entries.clone();
                self.edit(|s| {
                    let mut per_fixture: Vec<FixturePaletteValues> = Vec::new();
                    let mut push =
                        |fixture: FixtureId, v: &klight_model::AttributeValue| match per_fixture
                            .iter_mut()
                            .find(|e| e.fixture == fixture)
                        {
                            Some(e) => {
                                e.values.retain(|x| !x.same_slot(v));
                                e.values.push(v.clone());
                            }
                            None => per_fixture.push(FixturePaletteValues {
                                fixture,
                                values: vec![v.clone()],
                            }),
                        };
                    let mut generic = Vec::new();
                    for e in entries.iter().filter(|e| kind.accepts(e.value.kind())) {
                        match e.target {
                            Target::Fixture { id } | Target::Head { id, .. } => push(id, &e.value),
                            // Never in the programmer.
                            Target::Scene => {}
                            Target::Group { id } => {
                                // Per fixture the concrete value (a fan becomes each
                                // head's own position); the group value is the fallback.
                                if let Some(g) = s.group(id) {
                                    let len = u16::try_from(g.members.len()).unwrap_or(u16::MAX);
                                    for (i, m) in g.members.iter().enumerate() {
                                        let order = u16::try_from(i).unwrap_or(u16::MAX);
                                        push(m.fixture, &e.value.for_member(order, len));
                                    }
                                }
                                generic.retain(|x: &klight_model::AttributeValue| {
                                    !x.same_slot(&e.value)
                                });
                                generic.push(e.value.clone());
                            }
                        }
                    }
                    if per_fixture.is_empty() && generic.is_empty() {
                        return Err(CommandError::invalid(
                            "programmer has no values of that kind",
                        ));
                    }
                    let id: PaletteId = id.unwrap_or_else(|| s.next_palette_id());
                    let palette = Palette {
                        id,
                        name,
                        kind,
                        generic,
                        per_fixture,
                    };
                    match s.palettes.iter_mut().find(|p| p.id == id) {
                        Some(p) => *p = palette,
                        None => s.palettes.push(palette),
                    }
                    Ok(Vec::new())
                })
            }
            // Runtime commands never reach here.
            _ => Err(CommandError::invalid("not an edit command")),
        }
    }

    /// The effect function an animation widget can change.
    fn effect_kind(&self, id: FunctionId) -> Result<&FunctionKind, CommandError> {
        let f = self
            .show
            .function(id)
            .ok_or_else(|| CommandError::not_found(format!("function {}", id.0)))?;
        match f.kind {
            FunctionKind::MovementEffect(_) | FunctionKind::MatrixEffect(_) => Ok(&f.kind),
            _ => Err(CommandError::invalid(format!(
                "function {} is not a movement or matrix effect",
                id.0
            ))),
        }
    }

    /// Changes one control of an effect, live (SPEC §7.6, *Animation widget*).
    fn set_effect_override(
        &mut self,
        id: FunctionId,
        value: EffectOverride,
    ) -> Result<(), CommandError> {
        if !value.applies_to(self.effect_kind(id)?) {
            return Err(CommandError::invalid(format!(
                "function {} has no such control",
                id.0
            )));
        }
        let value = value
            .clamped()
            .ok_or_else(|| CommandError::invalid("not a number"))?
            .limited_to(self.effect_kind(id)?);
        let i = match self.rt.overrides.iter().position(|o| o.function == id) {
            Some(i) => i,
            None => {
                self.rt.overrides.push(EffectOverrides::new(id));
                self.rt.overrides.len() - 1
            }
        };
        let set = self.rt.overrides.get_mut(i).is_some_and(|o| o.set(value));
        if set {
            Ok(())
        } else {
            Err(CommandError::invalid("not a number"))
        }
    }

    /// The patterns of an animation widget that are movements of the show,
    /// in the order of the widget.
    fn animation_patterns(&self, widget: WidgetId) -> Result<Vec<FunctionId>, CommandError> {
        self.show
            .virtual_console
            .find(widget)
            .filter(|w| matches!(w.kind, WidgetKind::Animation))
            .ok_or_else(|| CommandError::not_found(format!("animation widget {}", widget.0)))?;
        Ok(self.show.animation_patterns(widget))
    }

    /// Plays a pattern of an animation widget, stopping the others (or stops
    /// it when it plays) and makes it the one the widget acts on (SPEC §7.6,
    /// *Movement patterns and frame*).
    fn select_animation_pattern(
        &mut self,
        widget: WidgetId,
        function: FunctionId,
    ) -> Result<(), CommandError> {
        let patterns = self.animation_patterns(widget)?;
        if !patterns.contains(&function) {
            return Err(CommandError::invalid(format!(
                "function {} is not a movement pattern of widget {}",
                function.0, widget.0
            )));
        }
        // The frame belongs to the widget: a pattern added after it was set
        // starts where the last one was drawn.
        let previous = self
            .show
            .animation_target(widget, &self.rt.pattern_selection)
            .filter(|p| *p != function);
        if let Some(previous) = previous {
            if !self.protected.functions.contains(&function) {
                self.copy_frame(previous, function)?;
            }
        }
        match self
            .rt
            .pattern_selection
            .iter_mut()
            .find(|s| s.widget == widget)
        {
            Some(s) => s.function = function,
            None => self
                .rt
                .pattern_selection
                .push(PatternSelection { widget, function }),
        }
        // A sandbox following the live: the pattern its user detached keeps
        // what they left, the others stop as they do on the live.
        let detached = self.protected.functions.contains(&function);
        if self.is_active(function) && !detached {
            return self.stop_function(function);
        }
        for other in patterns.into_iter().filter(|f| *f != function) {
            if self.is_active(other) && !self.protected.functions.contains(&other) {
                self.stop_function(other)?;
            }
        }
        if detached {
            return Ok(());
        }
        self.start_function(function)
    }

    /// Gives `to` the center, width and height overrides `from` has.
    fn copy_frame(&mut self, from: FunctionId, to: FunctionId) -> Result<(), CommandError> {
        let Some(o) = self.rt.overrides.iter().find(|o| o.function == from) else {
            return Ok(());
        };
        let values = [
            o.center_pan.map(EffectOverride::CenterPan),
            o.center_tilt.map(EffectOverride::CenterTilt),
            o.width.map(EffectOverride::Width),
            o.height.map(EffectOverride::Height),
        ];
        for value in values.into_iter().flatten() {
            self.set_effect_override(to, value)?;
        }
        Ok(())
    }

    /// Writes the center, width or height of an animation widget to every
    /// pattern of it (SPEC §7.6, *Movement patterns and frame*). The patterns
    /// must share their units.
    fn set_animation_frame(
        &mut self,
        widget: WidgetId,
        value: EffectOverride,
    ) -> Result<(), CommandError> {
        if !matches!(
            value,
            EffectOverride::CenterPan(_)
                | EffectOverride::CenterTilt(_)
                | EffectOverride::Width(_)
                | EffectOverride::Height(_)
        ) {
            return Err(CommandError::invalid(
                "only the center, width and height are the frame of a pattern",
            ));
        }
        let patterns = self.animation_patterns(widget)?;
        let units = |s: &Self, f: FunctionId| match s.show.function(f).map(|f| &f.kind) {
            Some(FunctionKind::MovementEffect(m)) => Some((m.relative, m.area)),
            _ => None,
        };
        let Some(first) = patterns.first().and_then(|f| units(self, *f)) else {
            return Err(CommandError::invalid("the widget has no movement pattern"));
        };
        let odd: Vec<String> = patterns
            .iter()
            .filter(|f| units(self, **f) != Some(first))
            .filter_map(|f| self.show.function(*f).map(|f| format!("\"{}\"", f.name)))
            .collect();
        if !odd.is_empty() {
            return Err(CommandError::invalid(format!(
                "the patterns of a widget must share their units (degrees, relative, or the same area): {} differ from the first",
                odd.join(", ")
            )));
        }
        // What the sandbox user shaped (detached) keeps what they left.
        let free: Vec<FunctionId> = patterns
            .into_iter()
            .filter(|f| !self.protected.functions.contains(f))
            .collect();
        for f in free {
            self.set_effect_override(f, value)?;
        }
        Ok(())
    }

    fn reset_effect_overrides(&mut self, id: FunctionId) -> Result<(), CommandError> {
        self.effect_kind(id)?;
        self.rt.overrides.retain(|o| o.function != id);
        Ok(())
    }

    /// Sets the speed of a running function (SPEC §7.6, *Function speed*).
    fn set_function_speed(&mut self, id: FunctionId, speed: f32) -> Result<(), CommandError> {
        let rate = speed_rate(speed)
            .ok_or_else(|| CommandError::invalid(format!("speed {speed} (1/16 to 16)")))?;
        self.with_playback(id, |p, _, ctx| p.set_rate(rate, ctx.now_us, ctx.music))
            .ok_or_else(|| CommandError::not_found(format!("running function {}", id.0)))
    }

    fn ctx_parts(&mut self) -> (Ctx<'_>, &mut Vec<Playback>, &mut Vec<SceneInstance>) {
        let rt = &mut self.rt;
        (
            Ctx::new(
                self.now_us,
                &rt.music,
                &rt.base,
                &self.compiled.channels,
                &rt.rest,
            ),
            &mut rt.playbacks,
            &mut rt.pool,
        )
    }

    fn is_active(&self, id: FunctionId) -> bool {
        self.rt.playbacks.iter().any(|p| p.id == id && !p.stopping)
    }

    pub fn start_function(&mut self, id: FunctionId) -> Result<(), CommandError> {
        self.start_playback(id, None, true)
    }

    /// Starts `id` at `level` (else at the level set for it before it ran,
    /// else full). A scene with `supersede` stops the scenes it covers
    /// (SPEC §8.3); a flash, which gives them back on release, and a restored
    /// state, which is already as it should be, do not.
    fn start_playback(
        &mut self,
        id: FunctionId,
        level: Option<u16>,
        supersede: bool,
    ) -> Result<(), CommandError> {
        if self.is_active(id) {
            return Ok(());
        }
        let cf = self
            .compiled
            .function(id)
            .cloned()
            .ok_or_else(|| CommandError::not_found(id))?;
        // A stopping copy is replaced by the new start.
        let now = self.now_us;
        let order = self.rt.next_order;
        self.rt.next_order += 1;
        let pending = self.rt.pending_levels.remove(&id).map(f32_to16);
        let level = level.or(pending).unwrap_or(u16::MAX);
        let started_beat = self.rt.music.beat_at(now);
        let kind = match cf {
            CompiledFunction::Scene(s) => PlaybackKind::Scene(s),
            CompiledFunction::Chaser(c) => {
                if c.steps.is_empty() {
                    return Err(CommandError::invalid("chaser has no valid steps"));
                }
                PlaybackKind::Chaser(Box::new(ChaserState::new(
                    c.clone(),
                    StepCursor::new(&c, seed_for(id, now, order), now, started_beat),
                    seed_for(id, now, order),
                )))
            }
            CompiledFunction::CueList(l) => PlaybackKind::CueList(CueState {
                list: l,
                current: None,
                cue_started_us: now,
            }),
            CompiledFunction::Movement(m) => PlaybackKind::Movement(m),
            CompiledFunction::Matrix(m) => PlaybackKind::Matrix(m),
            CompiledFunction::Collection(c) => {
                if c.members.is_empty() {
                    return Err(CommandError::invalid(
                        "collection has no playable functions",
                    ));
                }
                PlaybackKind::Collection(c)
            }
        };
        let mut p = Playback {
            id,
            level,
            order,
            kind,
            instances: Vec::with_capacity(4),
            stopping: false,
            started_us: now,
            started_beat,
            clock: FnClock::SHOW,
            groups: 0,
            effect_until: None,
        };
        {
            let (ctx, _, pool) = self.ctx_parts();
            p.start(pool, &ctx);
        }
        // Instances of the old stopping copy keep fading under the new one.
        let scene = match &p.kind {
            PlaybackKind::Scene(s) if supersede => Some((Arc::clone(s), p.level)),
            _ => None,
        };
        self.rt.playbacks.push(p);
        if let Some((scene, level)) = scene {
            self.stop_covered_scenes(&scene, level);
        }
        Ok(())
    }

    /// Stops the running scenes that `new`, just started, covers entirely: it
    /// writes every channel they write and wins on it (SPEC §8.3), so they
    /// would be listed as running with nothing left to show. They fade out
    /// under it, with their own times. In a sandbox, the scenes the user
    /// detached are left alone, as by *Stop all* (SPEC §8.5).
    fn stop_covered_scenes(&mut self, new: &CompiledScene, level: u16) {
        let channels = &self.compiled.channels;
        let kept = &self.protected.functions;
        let newest = self.rt.playbacks.len().saturating_sub(1);
        let covered: Vec<usize> = self
            .rt
            .playbacks
            .iter()
            .enumerate()
            .take(newest)
            .filter(|(_, p)| !p.stopping && !kept.contains(&p.id))
            .filter(|(_, p)| match &p.kind {
                PlaybackKind::Scene(old) => scene_covers(channels, new, level, old, p.level),
                _ => false,
            })
            .map(|(i, _)| i)
            .collect();
        if covered.is_empty() {
            return;
        }
        let (ctx, playbacks, _) = self.ctx_parts();
        let mut done = Vec::new();
        for i in covered {
            if playbacks.get_mut(i).is_some_and(|p| p.stop(&ctx)) {
                done.push(i);
            }
        }
        for i in done.into_iter().rev() {
            playbacks.remove(i);
        }
    }

    pub fn stop_function(&mut self, id: FunctionId) -> Result<(), CommandError> {
        let (ctx, playbacks, _) = self.ctx_parts();
        let mut found = false;
        let mut remove_now = Vec::new();
        for (i, p) in playbacks.iter_mut().enumerate() {
            if p.id == id && !p.stopping {
                found = true;
                if p.stop(&ctx) {
                    remove_now.push(i);
                }
            }
        }
        for i in remove_now.into_iter().rev() {
            playbacks.remove(i);
        }
        if found {
            Ok(())
        } else {
            Err(CommandError::not_found(format!("active function {}", id.0)))
        }
    }

    fn with_playback<R>(
        &mut self,
        id: FunctionId,
        f: impl FnOnce(&mut Playback, &mut Vec<SceneInstance>, &Ctx<'_>) -> R,
    ) -> Option<R> {
        let (ctx, playbacks, pool) = self.ctx_parts();
        let p = playbacks
            .iter_mut()
            .rev()
            .find(|p| p.id == id && !p.stopping)?;
        Some(f(p, pool, &ctx))
    }

    fn stop_solo_siblings(&mut self, widget: WidgetId) {
        let show = self.show.clone();
        let Some(parent) = show.virtual_console.parent_of(widget) else {
            return;
        };
        if !matches!(parent.kind, WidgetKind::SoloFrame { .. }) {
            return;
        }
        for sibling in &parent.children {
            if sibling.id == widget {
                continue;
            }
            if matches!(sibling.kind, WidgetKind::Button { action } if action.is_palette())
                && !self.protected.palettes.contains(&sibling.id)
            {
                self.remove_palette(sibling.id);
            }
            if let Some(f) = sibling
                .bound_function()
                .filter(|f| !self.protected.functions.contains(f))
            {
                let _ = self.stop_function(f);
            }
        }
    }

    fn frame_layout(&self, frame: WidgetId) -> Result<klight_model::vc::PageLayout, CommandError> {
        self.show
            .virtual_console
            .find(frame)
            .ok_or_else(|| CommandError::not_found(frame))?
            .kind
            .page_layout()
            .ok_or_else(|| CommandError::invalid("the widget is not a frame"))
    }

    fn frame_page(&self, frame: WidgetId) -> u16 {
        self.rt
            .frame_pages
            .iter()
            .find(|p| p.frame == frame)
            .map_or(0, |p| p.page)
    }

    fn set_frame_page(&mut self, frame: WidgetId, page: u16) {
        self.rt.frame_pages.retain(|p| p.frame != frame);
        if page != 0 {
            self.rt.frame_pages.push(FramePage { frame, page });
        }
    }

    /// Steps a frame one page; at the end of a frame that is not circular it
    /// stays where it is (not an error: a mapped button keeps being pressed).
    fn step_frame_page(&mut self, frame: WidgetId, forward: bool) -> Result<(), CommandError> {
        let layout = self.frame_layout(frame)?;
        if let Some(next) = step_page(self.frame_page(frame), layout, forward) {
            self.set_frame_page(frame, next);
        }
        Ok(())
    }

    fn apply_widget(
        &mut self,
        source: &CommandSource,
        cmd: Command,
    ) -> Result<Vec<String>, CommandError> {
        let show = self.show.clone();
        let id = match &cmd {
            Command::WidgetPress { id }
            | Command::WidgetRelease { id }
            | Command::WidgetSetValue { id, .. }
            | Command::WidgetSetPosition { id, .. } => *id,
            _ => return Ok(Vec::new()),
        };
        let w = show
            .virtual_console
            .find(id)
            .ok_or_else(|| CommandError::not_found(id))?;
        // A widget on a page that is not showing cannot be played (releasing
        // is always allowed so a held control never gets stuck).
        if !matches!(cmd, Command::WidgetRelease { .. })
            && !show.virtual_console.is_visible(id, &self.rt.frame_pages)
        {
            return Err(CommandError::invalid(
                "the widget is on a page that is not showing",
            ));
        }
        match (&w.kind, cmd) {
            (WidgetKind::Button { action }, Command::WidgetPress { .. }) => match action {
                ButtonAction::Toggle => {
                    let f = w
                        .function
                        .ok_or_else(|| CommandError::invalid("button has no function"))?;
                    if self.is_active(f) {
                        self.stop_function(f)?;
                    } else {
                        self.stop_solo_siblings(id);
                        self.start_function(f)?;
                    }
                }
                ButtonAction::Flash => {
                    let f = w
                        .function
                        .ok_or_else(|| CommandError::invalid("button has no function"))?;
                    self.stop_solo_siblings(id);
                    // Released, it gives back what it covered.
                    self.start_playback(f, None, false)?;
                }
                ButtonAction::Restart => {
                    let f = w
                        .function
                        .ok_or_else(|| CommandError::invalid("button has no function"))?;
                    self.stop_solo_siblings(id);
                    self.restart_function(f)?;
                }
                ButtonAction::Pause => {
                    let f = w
                        .function
                        .ok_or_else(|| CommandError::invalid("button has no function"))?;
                    self.with_playback(f, |p, _, ctx| p.toggle_pause(ctx.now_us, ctx.music))
                        .ok_or_else(|| {
                            CommandError::not_found(format!("active function {}", f.0))
                        })?;
                }
                ButtonAction::Speed => {
                    let f = w
                        .function
                        .ok_or_else(|| CommandError::invalid("button has no function"))?;
                    self.set_function_speed(f, w.props.speed)?;
                }
                ButtonAction::Palette | ButtonAction::PaletteFlash => {
                    let fade = self.palette_fade(id)?;
                    self.stop_solo_siblings(id);
                    self.press_palette(id, *action == ButtonAction::Palette, fade);
                }
                ButtonAction::Blackout => self.rt.blackout = !self.rt.blackout,
                ButtonAction::StopAll => self.stop_all(),
                ButtonAction::TapTempo => self.tap_tempo(source)?,
                ButtonAction::ResumeSync => self.resume_sync(source)?,
                ButtonAction::ReleaseBank => {
                    let frame = show
                        .virtual_console
                        .parent_of(id)
                        .ok_or_else(|| CommandError::invalid("the button is not inside a frame"))?;
                    let faders = self.faders_of(frame.id)?;
                    self.release_faders(source, &faders)?;
                }
                ButtonAction::ReleaseAll => {
                    let faders = self.all_faders();
                    self.release_faders(source, &faders)?;
                }
                ButtonAction::ResetFocus => {
                    let area = widget_area(w)?;
                    self.go_to_focus(area, Focus::WHOLE, w.props.glide)?;
                }
                ButtonAction::RecallFocus => {
                    let area = widget_area(w)?;
                    let p = w.props.focus.ok_or_else(|| {
                        CommandError::invalid("the button has no focus to recall")
                    })?;
                    let (x, y, zoom) = clamp_focus(p.x, p.y, p.zoom);
                    self.go_to_focus(area, Focus { x, y, zoom }, w.props.glide)?;
                }
            },
            (
                WidgetKind::Button {
                    action: ButtonAction::Flash,
                },
                Command::WidgetRelease { .. },
            ) => {
                if let Some(f) = w.function {
                    let _ = self.stop_function(f);
                }
            }
            (
                WidgetKind::Button {
                    action: ButtonAction::PaletteFlash,
                },
                Command::WidgetRelease { .. },
            ) => self.remove_palette(id),
            // The whole widget: Next, of a cue list or a chaser.
            (WidgetKind::CueList, Command::WidgetPress { .. }) => {
                let f = w
                    .function
                    .ok_or_else(|| CommandError::invalid("widget has no function"))?;
                self.step_function(f, true)?;
            }
            (WidgetKind::Slider { mode }, Command::WidgetSetValue { value, .. }) => {
                let v = finite01(value, "value")?;
                match mode {
                    SliderMode::GrandMaster => self.rt.grand_master = v,
                    SliderMode::Channel => self.move_channel_fader(id, v)?,
                    SliderMode::Speed => {
                        let f = w
                            .function
                            .ok_or_else(|| CommandError::invalid("slider has no function"))?;
                        // A fader is dragged continuously: while the function
                        // is stopped there is nothing to speed up, and that
                        // is not an error.
                        if self.is_active(f) {
                            self.set_function_speed(f, speed_from_fader(v))?;
                        }
                    }
                    SliderMode::Playback | SliderMode::Submaster => {
                        let f = w
                            .function
                            .ok_or_else(|| CommandError::invalid("slider has no function"))?;
                        self.set_playback_level(f, v)?;
                    }
                }
            }
            (WidgetKind::XyPad, Command::WidgetSetPosition { x, y, .. }) if w.is_position_pad() => {
                let (x, y) = (finite01(x, "x")?, finite01(y, "y")?);
                self.move_position_pad(id, x, y)?;
            }
            (WidgetKind::XyPad, Command::WidgetSetPosition { x, y, .. }) => {
                let (x, y) = (finite01(x, "x")?, finite01(y, "y")?);
                let area = widget_area(w)?;
                let current = self.focus_target(area)?;
                let (fx, fy) = focus_from_pad(x, y, current.zoom);
                self.go_to_focus(
                    area,
                    Focus {
                        x: fx,
                        y: fy,
                        zoom: current.zoom,
                    },
                    w.props.glide,
                )?;
            }
            // The pad drives the whole focus: its position the center, its
            // value the zoom (as on the knob), so a pad is usable on its own.
            (WidgetKind::XyPad, Command::WidgetSetValue { value, .. })
                if w.props.area.is_some() =>
            {
                let v = finite01(value, "value")?;
                let area = widget_area(w)?;
                let current = self.focus_target(area)?;
                let (x, y, zoom) = clamp_focus(current.x, current.y, zoom_from_knob(v));
                self.go_to_focus(area, Focus { x, y, zoom }, w.props.glide)?;
            }
            (WidgetKind::Knob, Command::WidgetSetValue { value, .. }) if w.props.area.is_some() => {
                let v = finite01(value, "value")?;
                let area = widget_area(w)?;
                let current = self.focus_target(area)?;
                let (x, y, zoom) = clamp_focus(current.x, current.y, zoom_from_knob(v));
                self.go_to_focus(area, Focus { x, y, zoom }, w.props.glide)?;
            }
            (WidgetKind::Knob, Command::WidgetSetValue { value, .. }) => {
                let v = finite01(value, "value")?;
                if let Some(f) = w.function {
                    self.set_playback_level(f, v)?;
                }
            }
            (WidgetKind::SpeedDial, Command::WidgetPress { .. }) => self.tap_tempo(source)?,
            (WidgetKind::SpeedDial, Command::WidgetSetValue { value, .. }) => {
                self.set_bpm_by_hand(source, f64::from(value))?;
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    /// With an external tempo source chosen only the operator may touch the
    /// tempo: it takes it over until they resume (SPEC §8.4).
    fn may_set_tempo(&self, source: &CommandSource) -> Result<(), CommandError> {
        match self.rt.music.selected() {
            SyncSource::Tap => Ok(()),
            _ => operator_only(source),
        }
    }

    fn tap_tempo(&mut self, source: &CommandSource) -> Result<(), CommandError> {
        self.may_set_tempo(source)?;
        self.rt.music.tap(self.now_us);
        Ok(())
    }

    fn set_bpm_by_hand(&mut self, source: &CommandSource, bpm: f64) -> Result<(), CommandError> {
        if !bpm.is_finite() || bpm <= 0.0 {
            return Err(CommandError::invalid("BPM must be positive"));
        }
        self.may_set_tempo(source)?;
        self.rt.music.set_manual_bpm(self.now_us, bpm);
        Ok(())
    }

    fn resume_sync(&mut self, source: &CommandSource) -> Result<(), CommandError> {
        operator_only(source)?;
        self.rt.music.resume();
        Ok(())
    }

    /// Slider semantics: > 0 starts the function at that level, 0 stops it.
    fn set_playback_level(&mut self, f: FunctionId, v: f32) -> Result<(), CommandError> {
        if v <= 0.0 {
            if self.is_active(f) {
                self.stop_function(f)?;
            }
            return Ok(());
        }
        if !self.is_active(f) {
            self.rt.pending_levels.insert(f, v);
            self.start_function(f)?;
        }
        self.with_playback(f, |p, _, _| p.level = f32_to16(v));
        Ok(())
    }

    fn stop_all(&mut self) {
        let kept = &self.protected.functions;
        let ids: Vec<FunctionId> = self
            .rt
            .playbacks
            .iter()
            .filter(|p| !p.stopping && !kept.contains(&p.id))
            .map(|p| p.id)
            .collect();
        for id in ids {
            let _ = self.stop_function(id);
        }
        let applied: Vec<WidgetId> = self
            .rt
            .live
            .iter()
            .filter(|l| l.applied && !self.protected.palettes.contains(&l.widget))
            .map(|l| l.widget)
            .collect();
        for id in applied {
            self.remove_palette(id);
        }
    }

    /// Starts a function from its beginning: a running one (paused or not) is
    /// stopped and started again at the level it had.
    fn restart_function(&mut self, id: FunctionId) -> Result<(), CommandError> {
        let level = self
            .rt
            .playbacks
            .iter()
            .find(|p| p.id == id && !p.stopping)
            .map(|p| p.level);
        if level.is_some() {
            self.stop_function(id)?;
        }
        self.start_playback(id, level, true)
    }

    /// The next or previous step of a chaser, or cue of a cue list. Going on
    /// starts a function that is stopped; going back needs it running.
    fn step_function(&mut self, id: FunctionId, forward: bool) -> Result<(), CommandError> {
        enum Steps {
            Chaser,
            Cues,
        }
        let kind = match self.compiled.function(id) {
            Some(CompiledFunction::Chaser(_)) => Steps::Chaser,
            Some(CompiledFunction::CueList(_)) => Steps::Cues,
            Some(_) => {
                return Err(CommandError::invalid(
                    "only a chaser or a cue list has steps to go through",
                ))
            }
            None => return Err(CommandError::not_found(id)),
        };
        if forward && !self.is_active(id) {
            return self.start_function(id);
        }
        let went = match (kind, forward) {
            (Steps::Cues, true) => return self.cue_go(id),
            (Steps::Cues, false) => self.with_playback(id, |p, pool, ctx| p.cue_back(pool, ctx)),
            (Steps::Chaser, _) => self
                .with_playback(id, |p, pool, ctx| p.chaser_step(pool, ctx, forward))
                .map(drop),
        };
        went.ok_or_else(|| CommandError::not_found(format!("active function {}", id.0)))
    }

    fn cue_go(&mut self, id: FunctionId) -> Result<(), CommandError> {
        if !matches!(
            self.compiled.function(id),
            Some(CompiledFunction::CueList(_))
        ) {
            return Err(CommandError::not_found(format!("cue list {}", id.0)));
        }
        if !self.is_active(id) {
            return self.start_function(id);
        }
        self.with_playback(id, |p, pool, ctx| {
            if p.clock.is_paused() {
                p.toggle_pause(ctx.now_us, ctx.music);
            } else {
                p.cue_go(pool, ctx);
            }
        });
        Ok(())
    }

    fn apply_runtime(&mut self, source: &CommandSource, cmd: Command) -> EditResult {
        match cmd {
            Command::StartFunction { id } => self.start_function(id)?,
            Command::StopFunction { id } => self.stop_function(id)?,
            Command::ToggleFunction { id } => {
                if self.is_active(id) {
                    self.stop_function(id)?;
                } else {
                    self.start_function(id)?;
                }
            }
            Command::StopAll => self.stop_all(),
            Command::SetFunctionLevel { id, level } => {
                let level = finite01(level, "level")?;
                if self.compiled.function(id).is_none() {
                    return Err(CommandError::not_found(id));
                }
                if self
                    .with_playback(id, |p, _, _| p.level = f32_to16(level))
                    .is_none()
                {
                    self.rt.pending_levels.insert(id, level);
                }
            }
            Command::SetFunctionSpeed { id, speed } => self.set_function_speed(id, speed)?,
            Command::SetEffectOverride { id, value } => self.set_effect_override(id, value)?,
            Command::ResetEffectOverrides { id } => self.reset_effect_overrides(id)?,
            Command::SelectAnimationPattern { widget, function } => {
                self.select_animation_pattern(widget, function)?;
            }
            Command::SetAnimationFrame { widget, value } => {
                self.set_animation_frame(widget, value)?;
            }
            Command::CueGo { id } => self.cue_go(id)?,
            Command::CueBack { id } => {
                self.with_playback(id, |p, pool, ctx| p.cue_back(pool, ctx))
                    .ok_or_else(|| CommandError::not_found(format!("active cue list {}", id.0)))?;
            }
            Command::CuePause { id } => {
                self.with_playback(id, |p, _, ctx| p.toggle_pause(ctx.now_us, ctx.music))
                    .ok_or_else(|| CommandError::not_found(format!("active cue list {}", id.0)))?;
            }
            Command::CueGoTo { id, index } => {
                if !self.is_active(id) {
                    self.start_function(id)?;
                }
                let ok = self
                    .with_playback(id, |p, pool, ctx| p.cue_goto(pool, ctx, index as usize))
                    .unwrap_or(false);
                if !ok {
                    return Err(CommandError::not_found(format!("cue {index}")));
                }
            }
            Command::StepFunction { id, forward } => self.step_function(id, forward)?,
            Command::ChaserGoTo { id, index } => {
                let is_chaser = matches!(
                    self.show.function(id).map(|f| &f.kind),
                    Some(klight_model::FunctionKind::Chaser(_))
                );
                if !is_chaser {
                    return Err(CommandError::not_found(format!("chaser {}", id.0)));
                }
                // A chaser that was stopped starts on the step at once.
                let immediate = !self.is_active(id);
                if immediate {
                    self.start_function(id)?;
                }
                let ok = self
                    .with_playback(id, |p, pool, ctx| {
                        p.chaser_goto(pool, ctx, index as usize, immediate)
                    })
                    .unwrap_or(false);
                if !ok {
                    return Err(CommandError::not_found(format!("chaser step {index}")));
                }
            }
            Command::ProgrammerSet { target, value } => {
                if value.targets_service_channel() {
                    return Err(CommandError::invalid(
                        "service channels are controlled by dedicated actions",
                    ));
                }
                if target == Target::Scene {
                    return Err(CommandError::invalid(
                        "only the values of a scene can mean the whole scene",
                    ));
                }
                if self.compiled.expand_target(&self.show, &target).is_empty() {
                    return Err(CommandError::not_found(format!("target {target:?}")));
                }
                self.rt
                    .programmer_entries
                    .retain(|e| !(e.target == target && e.value.same_slot(&value)));
                self.rt
                    .programmer_entries
                    .push(ProgrammerEntry { target, value });
                return Ok(self.rebuild_programmer());
            }
            Command::ProgrammerClear => {
                self.rt.programmer_entries.clear();
                self.rebuild_programmer();
                let kept = &self.protected.faders;
                self.rt
                    .raw
                    .iter_mut()
                    .for_each(|r| raw::clear_keeping(r, kept));
            }
            Command::ReleaseWidgetChannels { widget } => {
                let faders = self.faders_of(widget)?;
                self.release_faders(source, &faders)?;
            }
            Command::ReleaseAllWidgetChannels => {
                let faders = self.all_faders();
                self.release_faders(source, &faders)?;
            }
            Command::SetChannel {
                universe,
                address,
                value,
            } => {
                let i = self
                    .compiled
                    .universe_index(universe)
                    .ok_or_else(|| CommandError::not_found(universe))?;
                if address == 0 || usize::from(address) > UNIVERSE_SIZE {
                    return Err(CommandError::invalid("address must be in 1..=512"));
                }
                if let Some(universe) = self.rt.raw.get_mut(i) {
                    raw::set_desk(universe, usize::from(address) - 1, value);
                }
            }
            Command::ClearChannels { universe } => match universe {
                Some(u) => {
                    let i = self
                        .compiled
                        .universe_index(u)
                        .ok_or_else(|| CommandError::not_found(u))?;
                    let kept = &self.protected.faders;
                    if let Some(r) = self.rt.raw.get_mut(i) {
                        raw::clear_keeping(r, kept);
                    }
                }
                None => {
                    let kept = &self.protected.faders;
                    self.rt
                        .raw
                        .iter_mut()
                        .for_each(|r| raw::clear_keeping(r, kept));
                }
            },
            Command::SetGrandMaster { level } => {
                self.rt.grand_master = finite01(level, "grand master")?
            }
            Command::SetAreaFocus {
                area,
                x,
                y,
                zoom,
                glide,
            } => {
                if ![x, y, zoom].iter().all(|v| v.is_finite()) {
                    return Err(CommandError::invalid("a focus needs numbers"));
                }
                let (x, y, zoom) = clamp_focus(x, y, zoom);
                self.go_to_focus(area, Focus { x, y, zoom }, glide)?;
            }
            Command::ResetAreaFocus { area, glide } => {
                self.go_to_focus(area, Focus::WHOLE, glide)?;
            }
            Command::SetBlackout { on } => self.rt.blackout = on,
            Command::ToggleBlackout => self.rt.blackout = !self.rt.blackout,
            Command::ReleaseControl { control } => {
                self.rt.holds.remove(&control);
            }
            Command::TapTempo => self.tap_tempo(source)?,
            Command::SetBpm { bpm } => self.set_bpm_by_hand(source, bpm)?,
            Command::SetTempoSource { source: chosen } => {
                operator_only(source)?;
                if chosen == SyncSource::Link && !self.config.link_available {
                    return Err(CommandError::invalid(NO_LINK));
                }
                self.rt.music.select(self.now_us, chosen);
            }
            Command::ResumeSync => self.resume_sync(source)?,
            Command::ClockPulse { at_us } => {
                time_source_only(source)?;
                self.rt.music.clock_pulse(at_us.min(self.now_us));
            }
            Command::LinkTempo { bpm, beat, at_us } => {
                time_source_only(source)?;
                if !bpm.is_finite() || bpm <= 0.0 {
                    return Err(CommandError::invalid("BPM must be positive"));
                }
                if !beat.is_finite() {
                    return Err(CommandError::invalid("the beat is not a number"));
                }
                self.rt.music.link(self.now_us, bpm, beat, at_us);
            }
            Command::Os2lBeat {
                bpm,
                pos,
                change,
                at_us,
            } => {
                time_source_only(source)?;
                if !bpm.is_finite() || bpm <= 0.0 {
                    return Err(CommandError::invalid("BPM must be positive"));
                }
                self.rt
                    .music
                    .os2l_beat(self.now_us, bpm, pos, change, at_us);
            }
            Command::FramePageNext { frame } => self.step_frame_page(frame, true)?,
            Command::FramePagePrevious { frame } => self.step_frame_page(frame, false)?,
            Command::FrameSetPage { frame, page } => {
                let layout = self.frame_layout(frame)?;
                if page >= layout.pages {
                    return Err(CommandError::invalid(format!(
                        "page {} does not exist (the frame has {})",
                        u32::from(page) + 1,
                        layout.pages
                    )));
                }
                self.set_frame_page(frame, page);
            }
            cmd @ (Command::WidgetPress { .. }
            | Command::WidgetRelease { .. }
            | Command::WidgetSetValue { .. }
            | Command::WidgetSetPosition { .. }) => {
                return self.apply_widget(source, cmd);
            }
            Command::SetSandboxOpen { open } => {
                internal_only(source)?;
                self.rt.sandbox_open = open;
            }
            Command::CommitSandbox { commands } => {
                internal_only(source)?;
                return self.commit_sandbox(commands);
            }
            Command::SandboxFollowLive { .. } => {
                return Err(CommandError::invalid(
                    "following the live is done in a sandbox",
                ));
            }
            Command::SetMode { mode, pin } => {
                if mode == OperatingMode::Design && self.rt.sandbox_open {
                    return Err(CommandError::SandboxOpen);
                }
                if mode == OperatingMode::Design && source.is_remote() {
                    if let Some(required) = &self.show.settings.design_pin {
                        if pin.as_deref() != Some(required.as_str()) {
                            return Err(CommandError::BadPin);
                        }
                    }
                }
                self.rt.mode = mode;
                if mode == OperatingMode::Show {
                    self.end_preview();
                }
            }
            Command::SetPreview { values, members } => {
                if self.rt.mode == OperatingMode::Show {
                    return Err(CommandError::ShowModeLocked);
                }
                self.rt.preview_values = values;
                self.rt.preview_members = members;
                self.rt.preview_until = Some(self.now_us.saturating_add(PREVIEW_HOLD_US));
                self.rebuild_preview();
            }
            Command::ClearPreview => self.end_preview(),
            _ => return Err(CommandError::invalid("unsupported command")),
        }
        Ok(Vec::new())
    }

    // ------------------------------------------------------------------- tick

    /// Advances time and computes the output frames. Allocation-free in the
    /// steady state (no commands, no discrete state change).
    pub fn tick(&mut self, now_us: u64) {
        self.now_us = self.now_us.max(now_us);
        let now = self.now_us;
        if self.rt.music.update(now) {
            self.dirty = true;
        }

        if self.rt.preview_until.is_some_and(|until| now >= until) {
            self.end_preview();
        }

        // 1. Advance playbacks.
        {
            let rt = &mut self.rt;
            let ctx = Ctx::new(now, &rt.music, &rt.base, &self.compiled.channels, &rt.rest);
            for p in rt.playbacks.iter_mut() {
                if p.advance(&mut rt.pool, &ctx) {
                    self.dirty = true;
                }
            }
            let before = rt.playbacks.len();
            rt.playbacks.retain(|p| !p.is_done());
            if rt.playbacks.len() != before {
                self.dirty = true;
            }
        }

        // A focus that glides.
        for f in &mut self.rt.focus {
            if f.advance(now) {
                self.dirty = true;
            }
        }

        // Releases that are over free their channels.
        let mut released = false;
        for universe in &mut self.rt.raw {
            released |= raw::expire(universe, now);
        }
        if released {
            self.dirty = true;
        }

        // 2. Render layers: the scenes first (also those fading out), as a
        // relative movement adds to what they give.
        let channels = &self.compiled.channels;
        self.rt.base.clear();
        self.rt.effects.clear();
        for p in &self.rt.playbacks {
            p.render_base(now, channels, &mut self.rt.base, &mut self.rt.mix);
        }
        let bpm = self.rt.music.bpm();
        for p in &self.rt.playbacks {
            // Effects stop at once, unless they have a fade out of their own.
            if p.stopping && p.effect_until.is_none() {
                continue;
            }
            // An effect runs from the start of its function or chaser step.
            let (start_us, start_beat, t) = match &p.kind {
                PlaybackKind::Chaser(c) => {
                    let (us, beat) = c.current_start();
                    (us, beat, p.render_time(now))
                }
                _ => (p.started_us, p.started_beat, p.render_time(now)),
            };
            let beat = p.render_beat(now, &self.rt.music);
            let turns = |period| cycle_turns(period, start_us, start_beat, t, beat);
            let remaining = p.effect_until.map(|until| until.saturating_sub(t));
            let base = &self.rt.base;
            let focus = &self.rt.focus;
            let overrides = &self.rt.overrides;
            let of = |f: FunctionId| overrides.iter().find(|o| o.function == f);
            let movement = |m: &CompiledMovement, layer: &mut Layer| {
                let size = movement_size(&m.effect, bpm, t.saturating_sub(start_us), remaining);
                let focus = m
                    .area_slot
                    .and_then(|i| focus.get(i))
                    .map_or(Focus::WHOLE, |f| f.now);
                render_movement(
                    m,
                    of(m.function),
                    turns(m.effect.period),
                    size,
                    focus,
                    base,
                    channels,
                    layer,
                );
            };
            let matrix = |m: &CompiledMatrix, layer: &mut Layer| {
                let e = &m.effect;
                let size = effect_size(
                    e.fade_in,
                    e.fade_out,
                    bpm,
                    t.saturating_sub(start_us),
                    remaining,
                );
                let level = scale(p.level, f32_to16(size));
                render_matrix(m, of(m.function), turns(m.cycle()), level, channels, layer);
            };
            let effects = &mut self.rt.effects;
            let collection = match &p.kind {
                PlaybackKind::Movement(m) => {
                    movement(m, effects);
                    None
                }
                PlaybackKind::Matrix(m) => {
                    matrix(m, effects);
                    None
                }
                PlaybackKind::Collection(c) => Some(c),
                PlaybackKind::Chaser(state) => match state.current_content() {
                    Some(StepContent::Movement(m)) => {
                        movement(m, effects);
                        None
                    }
                    Some(StepContent::Matrix(m)) => {
                        matrix(m, effects);
                        None
                    }
                    Some(StepContent::Collection(c)) => Some(c),
                    Some(StepContent::Scene(_) | StepContent::Chaser(_)) | None => None,
                },
                PlaybackKind::Scene(_) | PlaybackKind::CueList(_) => None,
            };
            if let Some(c) = collection {
                c.movements.iter().for_each(|m| movement(m, effects));
                c.matrices.iter().for_each(|m| matrix(m, effects));
            }
        }

        // Applied palettes, over what the scenes and effects give.
        // A button leaves the published state when its fade out starts:
        // nothing to publish when it ends.
        self.rt.live.retain(|l| !l.finished(now));
        live::render(
            &self.rt.live,
            &self.compiled.palette_buttons,
            now,
            self.rt.rest_us,
            channels,
            &self.rt.rest,
            [&self.rt.base, &self.rt.effects],
            &mut self.rt.palettes,
        );

        // 3. Merge and write frames.
        merge(
            channels,
            [
                &self.rt.base,
                &self.rt.effects,
                &self.rt.palettes,
                &self.rt.programmer,
            ],
            &self.rt.preview,
            &self.rt.rest,
            f32_to16(self.rt.grand_master),
            self.rt.blackout,
            &mut self.rt.merged,
            &mut self.frames,
        );
        apply_raw_channels(
            &self.rt.raw,
            &self.compiled.address_classes,
            f32_to16(self.rt.grand_master),
            self.rt.blackout,
            now,
            &mut self.frames,
        );
        hold_position_limits(channels, &mut self.frames);
        hold_positions(
            channels,
            [
                &self.rt.base,
                &self.rt.effects,
                &self.rt.palettes,
                &self.rt.programmer,
            ],
            &self.rt.preview,
            &self.rt.raw,
            &self.rt.merged,
            &self.frames,
            &mut self.rt.rest,
        );
        self.rt.rest_us = now;
        self.meter_faders(now);
        for (frame, slot) in self.frames.iter().zip(&self.outputs) {
            slot.write(frame);
        }

        self.shared
            .beat
            .store(self.rt.music.beat_at(now), Ordering::Relaxed);
        if self.dirty {
            self.publish_snapshot();
        }
    }

    /// What each channel gives when no layer sets it: for a copy of this
    /// engine (see [`Self::set_rest`]).
    pub fn rest(&self) -> &[u16] {
        &self.rt.rest
    }

    /// Puts the lights where those of another engine of the same show are.
    pub(crate) fn set_rest(&mut self, rest: &[u16]) {
        if rest.len() == self.rt.rest.len() {
            self.rt.rest.copy_from_slice(rest);
        }
    }

    /// Restores a persisted runtime state (after a restart). Fades are
    /// skipped: the stage goes straight back to where it was.
    pub fn restore(&mut self, now_us: u64, state: &RuntimeState) -> Vec<String> {
        self.now_us = self.now_us.max(now_us);
        let mut warnings = Vec::new();
        self.rt.mode = state.mode;
        self.rt.grand_master = if state.grand_master.is_finite() {
            state.grand_master.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.rt.blackout = state.blackout;
        let mut tempo = state.tempo.clone();
        if tempo.sync == SyncSource::Link && !self.config.link_available {
            tempo.reset_sync();
            warnings.push(format!("tempo source back to Tap: {NO_LINK}"));
        }
        self.rt.music.restore(self.now_us, &tempo);
        self.rt.programmer_entries = state.programmer.clone();
        warnings.extend(self.rebuild_programmer());
        warnings.extend(self.restore_channels(state));
        for a in &state.active {
            self.restore_active(a, &mut warnings);
        }
        self.rt.overrides.clear();
        for o in &state.effect_overrides {
            let o = o.clamped();
            let known = self.effect_kind(o.function).is_ok();
            if known && !self.rt.overrides.iter().any(|x| x.function == o.function) {
                self.rt.overrides.push(o);
            } else if known {
                warnings.push(format!(
                    "effect {} has overrides twice: the first one is kept",
                    o.function.0
                ));
            } else {
                warnings.push(format!(
                    "effect {} not found: overrides dropped",
                    o.function.0
                ));
            }
        }
        self.rt.pattern_selection = state.pattern_selection.clone();
        self.prune_pattern_selection();
        self.rt.live.clear();
        for &id in &state.palettes {
            match self.palette_fade(id) {
                Ok(_) if !self.rt.live.iter().any(|l| l.widget == id) => {
                    self.rt.live.push(LivePalette {
                        widget: id,
                        applied: true,
                        start: u16::MAX,
                        since_us: self.now_us,
                        fade_us: 0,
                    });
                }
                Ok(_) => {}
                Err(e) => warnings.push(format!("could not restore palette button {}: {e}", id.0)),
            }
        }
        self.sync_faders();
        // Publish right away: nothing may observe (or persist) the
        // pre-restore state once restore() has returned.
        self.publish_snapshot();
        warnings
    }

    /// The compiled show the edit helpers read: the batch's, while a sandbox
    /// commit has changed its patch.
    fn edit_compiled(&self) -> Arc<CompiledShow> {
        self.batch_compiled
            .clone()
            .unwrap_or_else(|| self.compiled.clone())
    }

    // -------------------------------------------------- sandbox (SPEC §8.5)

    /// What the commands applied from now on leave alone (see `protected`).
    pub(crate) fn protect(&mut self, detached: crate::sandbox::Detached) {
        self.protected = detached;
    }

    /// Takes back what [`Self::protect`] was given.
    pub(crate) fn unprotect(&mut self) -> crate::sandbox::Detached {
        std::mem::take(&mut self.protected)
    }

    /// A function takes at once the state the live gives it: running as
    /// `live` says, or stopped with `None`, with no fade.
    pub(crate) fn follow_function(
        &mut self,
        id: FunctionId,
        live: Option<&ActiveFunction>,
        overrides: Option<&EffectOverrides>,
    ) -> Vec<String> {
        let mut warnings = Vec::new();
        self.rt.playbacks.retain(|p| p.id != id);
        self.rt.pending_levels.remove(&id);
        if let Some(a) = live {
            self.restore_active(a, &mut warnings);
        }
        self.rt.overrides.retain(|o| o.function != id);
        if let Some(o) = overrides.filter(|_| self.effect_kind(id).is_ok()) {
            self.rt.overrides.push(o.clamped());
        }
        self.dirty = true;
        warnings
    }

    /// A channel fader takes at once what it holds on the live (its channels
    /// and level), or holds nothing.
    pub(crate) fn follow_fader(&mut self, widget: WidgetId, live: &RuntimeState) {
        for u in &mut self.rt.raw {
            raw::forget(u, widget);
        }
        let compiled = self.compiled.clone();
        if let Some(f) = compiled.faders.iter().find(|f| f.widget == widget) {
            let held = live
                .channels
                .iter()
                .filter(|c| c.widget == Some(widget) && !c.releasing);
            for c in held {
                let address = c.address.wrapping_sub(1);
                let drives = f.drives().any(|t| {
                    t.universe == c.universe && (t.coarse == address || t.fine == address)
                });
                let universe = compiled
                    .universe_index(c.universe)
                    .filter(|_| drives && usize::from(address) < UNIVERSE_SIZE)
                    .and_then(|i| self.rt.raw.get_mut(i));
                if let Some(u) = universe {
                    raw::take_byte(u, address, c.value, widget);
                }
            }
            for t in f.drives().filter(|t| t.fine != NO_ADDR) {
                let Some(u) = compiled
                    .universe_index(t.universe)
                    .and_then(|i| self.rt.raw.get_mut(i))
                else {
                    continue;
                };
                let held = |a: u16| u.get(usize::from(a)).and_then(RawChannel::holder);
                if held(t.coarse) == Some(widget) && held(t.fine) == Some(widget) {
                    raw::join(u, t.coarse, t.fine);
                }
            }
        }
        let saved = live.faders.iter().find(|f| f.widget == widget);
        if let (Some(saved), Some(s)) = (
            saved,
            self.rt.faders.iter_mut().find(|s| s.widget == widget),
        ) {
            s.set_position(saved);
        }
        self.sync_faders();
        self.dirty = true;
    }

    /// A palette button is applied, or not, as on the live, with no fade.
    pub(crate) fn follow_palette(&mut self, widget: WidgetId, applied: bool) {
        self.rt.live.retain(|l| l.widget != widget);
        if applied && self.palette_fade(widget).is_ok() {
            self.rt.live.push(LivePalette {
                widget,
                applied: true,
                start: u16::MAX,
                since_us: self.now_us,
                fade_us: 0,
            });
        }
        self.dirty = true;
    }

    /// Starts one function as a saved state has it, straight where it was.
    fn restore_active(&mut self, a: &ActiveFunction, warnings: &mut Vec<String>) {
        let level = if a.level.is_finite() {
            a.level.clamp(0.0, 1.0)
        } else {
            1.0
        };
        if let Err(e) = self.start_playback(a.id, Some(f32_to16(level)), false) {
            warnings.push(format!("could not restore function {}: {e}", a.id.0));
            return;
        }
        let now = self.now_us;
        let bpm = self.rt.music.bpm();
        let id = a.id;
        let position = a.position;
        let (ctx, playbacks, pool) = self.ctx_parts();
        if let Some(p) = playbacks.iter_mut().rev().find(|p| p.id == id) {
            p.level = f32_to16(level);
            match (&mut p.kind, position) {
                (PlaybackKind::CueList(state), Some(pos)) => {
                    if let Some(cue) = state.list.cues.get(pos as usize) {
                        state.current = Some(pos as usize);
                        let scene = cue.scene.clone();
                        p.instances.clear();
                        let mut inst = SceneInstance::default();
                        inst.rebind(scene, now, bpm, ctx.base, ctx.rest);
                        p.instances.push(inst);
                    }
                }
                (PlaybackKind::Chaser(state), Some(pos)) => {
                    // `pos` is the step's place in the show's chaser.
                    let found = state
                        .chaser
                        .steps
                        .iter()
                        .enumerate()
                        .find(|(_, s)| s.index == pos as usize)
                        .map(|(i, s)| (i, s.content.clone()));
                    if let Some((i, content)) = found {
                        state.cur.restore(&state.chaser, i, a.shuffle.as_ref());
                        p.show_now(pool, &content, &ctx);
                    }
                }
                _ => p.snap(&ctx),
            }
            if let Some(rate) = speed_rate(a.speed) {
                p.set_rate(rate, now, ctx.music);
            } else {
                warnings.push(format!(
                    "function {} has speed {} (1/16 to 16): restored at x1",
                    id.0, a.speed
                ));
            }
            if a.paused {
                p.toggle_pause(now, ctx.music);
            }
        }
    }

    /// The raw channels and the faders holding them. A channel that was being
    /// released stays released.
    fn restore_channels(&mut self, state: &RuntimeState) -> Vec<String> {
        let mut warnings = Vec::new();
        for c in state.channels.iter().filter(|c| !c.releasing) {
            let address = c.address.wrapping_sub(1);
            // A fader only gets back a channel it still drives.
            let drives = c.widget.is_none_or(|w| {
                self.compiled_fader(w).is_some_and(|f| {
                    f.drives().any(|t| {
                        t.universe == c.universe && (t.coarse == address || t.fine == address)
                    })
                })
            });
            let universe = self
                .compiled
                .universe_index(c.universe)
                .filter(|_| drives && usize::from(address) < UNIVERSE_SIZE)
                .and_then(|i| self.rt.raw.get_mut(i));
            match (universe, c.widget) {
                (Some(u), Some(w)) => raw::take_byte(u, address, c.value, w),
                (Some(u), None) => raw::set_desk(u, usize::from(address), Some(c.value)),
                (None, _) => warnings.push(format!(
                    "raw channel {}/{} not restored",
                    c.universe.0, c.address
                )),
            }
        }
        let compiled = self.compiled.clone();
        for f in &compiled.faders {
            for t in f.drives().filter(|t| t.fine != NO_ADDR) {
                let Some(universe) = compiled
                    .universe_index(t.universe)
                    .and_then(|i| self.rt.raw.get_mut(i))
                else {
                    continue;
                };
                let held = |a: u16| universe.get(usize::from(a)).and_then(RawChannel::holder);
                if held(t.coarse) == Some(f.widget) && held(t.fine) == Some(f.widget) {
                    raw::join(universe, t.coarse, t.fine);
                }
            }
        }
        for saved in &state.faders {
            if let Some(f) = self.rt.faders.iter_mut().find(|f| f.widget == saved.widget) {
                f.set_position(saved);
            }
        }
        warnings
    }
}

/// Whether `new` (at `new_level`), started after `old`, leaves nothing of
/// `old` (at `old_level`) in the output: every channel `old` writes is also
/// written by `new`, and on an HTP channel `new` is not lower. A scene that
/// writes nothing is never covered.
fn scene_covers(
    channels: &[LogicalChannel],
    new: &CompiledScene,
    new_level: u16,
    old: &CompiledScene,
    old_level: u16,
) -> bool {
    !old.entries.is_empty()
        && old.entries.iter().all(|e| {
            let Some(lc) = channels.get(e.channel as usize) else {
                return false;
            };
            let mut writes = new.entries.iter().filter(|n| n.channel == e.channel);
            match lc.merge {
                Merge::Ltp => writes.next().is_some(),
                Merge::Htp => writes
                    .map(|n| scale(n.value, new_level))
                    .max()
                    .is_some_and(|v| v >= scale(e.value, old_level)),
            }
        })
}

/// A button that applies a palette to its group.
fn is_palette_button(w: &Widget) -> bool {
    matches!(
        w.kind,
        WidgetKind::Button {
            action: ButtonAction::Palette | ButtonAction::PaletteFlash
        }
    )
}

/// Takes a deleted group off every widget that still names it.
fn forget_group(widgets: &mut [Widget], id: GroupId) {
    for w in widgets {
        if w.props.group == Some(id) {
            w.props.group = None;
        }
        forget_group(&mut w.children, id);
    }
}

/// Takes the bindings `gone` picks off the faders.
fn unbind(widgets: &mut [Widget], gone: &dyn Fn(&ChannelBinding) -> bool) {
    for w in widgets {
        if w.props.channel.as_ref().is_some_and(gone) {
            w.props.channel = None;
        }
        unbind(&mut w.children, gone);
    }
}

/// Refuses an assignment the driver could never use (SPEC §9.4), or a Mk2
/// output another universe already drives, whichever command brings it into
/// the show.
fn check_output(
    show: &Show,
    universe: UniverseId,
    output: Option<&klight_model::patch::OutputAssignment>,
) -> Result<(), CommandError> {
    let Some(o) = output else {
        return Ok(());
    };
    o.check().map_err(CommandError::invalid)?;
    if let Some(other) = show
        .universes
        .iter()
        .find(|u| u.id != universe && u.output.as_ref().is_some_and(|x| x.same_mk2_output(o)))
    {
        return Err(CommandError::invalid(format!(
            "Mk2 output {} is already used by universe {}",
            o.mk2_output(),
            other.id.0
        )));
    }
    Ok(())
}

fn check_palette(p: &Palette) -> Result<(), CommandError> {
    let all = p
        .generic
        .iter()
        .chain(p.per_fixture.iter().flat_map(|e| e.values.iter()));
    for v in all {
        if v.targets_service_channel() {
            return Err(CommandError::invalid(
                "service channels cannot be stored in palettes",
            ));
        }
        if !p.kind.accepts(v.kind()) {
            return Err(CommandError::invalid(format!(
                "value {v:?} does not belong in a {:?} palette",
                p.kind
            )));
        }
    }
    Ok(())
}

/// Unpatches `ids` and drops every reference to them (scene values, fader
/// bindings, group members, palette entries, stage places). Nothing changes
/// if one of them is not patched.
fn unpatch(s: &mut Show, ids: &[FixtureId]) -> EditResult {
    if ids.is_empty() {
        return Err(CommandError::invalid("no fixture picked"));
    }
    if let Some(id) = ids.iter().find(|id| s.fixture(**id).is_none()) {
        return Err(CommandError::not_found(*id));
    }
    // A whole selection checked against every scene value: a set, not a scan.
    let ids: BTreeSet<FixtureId> = ids.iter().copied().collect();
    let ids = &ids;
    s.fixtures.retain(|f| !ids.contains(&f.id));
    leave_scenes(
        s,
        |t| matches!(*t, Target::Fixture { id } if ids.contains(&id)),
    );
    unbind(
        &mut s.virtual_console.widgets,
        &|b| matches!(*b, ChannelBinding::FixtureChannel { fixture, .. } if ids.contains(&fixture)),
    );
    for g in &mut s.groups {
        g.members.retain(|m| !ids.contains(&m.fixture));
    }
    for p in &mut s.palettes {
        p.per_fixture.retain(|e| !ids.contains(&e.fixture));
    }
    let ids: Vec<FixtureId> = ids.iter().copied().collect();
    s.stage.unplace(&ids);
    Ok(Vec::new())
}

/// The functions picked together for one command: at least one, all in the show.
fn check_functions(show: &Show, ids: &[FunctionId]) -> Result<(), CommandError> {
    if ids.is_empty() {
        return Err(CommandError::invalid("no function picked"));
    }
    match ids.iter().find(|id| show.function(**id).is_none()) {
        Some(id) => Err(CommandError::not_found(*id)),
        None => Ok(()),
    }
}

fn check_function(f: &Function) -> Result<(), CommandError> {
    let check_values = |values: &[SceneValue]| -> Result<(), CommandError> {
        for v in values {
            let service = match &v.value {
                ValueSource::Explicit { value } => value.targets_service_channel(),
                ValueSource::Channel { channel, .. } => {
                    if !matches!(v.target, Target::Fixture { .. }) {
                        return Err(CommandError::invalid(
                            "channel values need a single fixture as target",
                        ));
                    }
                    matches!(
                        channel,
                        ChannelRef::Dmx {
                            attribute: Attribute::Maintenance,
                            ..
                        }
                    )
                }
                ValueSource::Palette { .. } => false,
            };
            if service {
                return Err(CommandError::invalid(
                    "service channels cannot be stored in scenes or cues",
                ));
            }
        }
        Ok(())
    };
    match &f.kind {
        FunctionKind::Scene(s) => {
            let light = |t: &Target| matches!(t, Target::Fixture { .. } | Target::Group { .. });
            if !s.members.iter().all(light) {
                return Err(CommandError::invalid(
                    "the lights of a scene are groups and fixtures",
                ));
            }
            check_values(&s.values)
        }
        FunctionKind::CueList(c) => c.cues.iter().try_for_each(|cue| {
            if cue.values.iter().any(|v| v.target == Target::Scene) {
                return Err(CommandError::invalid(
                    "only the values of a scene can mean the whole scene",
                ));
            }
            check_values(&cue.values)
        }),
        FunctionKind::Chaser(c) => {
            if c.steps.iter().any(|s| s.scene == f.id) {
                return Err(CommandError::invalid("chaser cannot reference itself"));
            }
            Ok(())
        }
        // Members of the wrong type are dropped with a warning when compiled.
        FunctionKind::Collection(_)
        | FunctionKind::MovementEffect(_)
        | FunctionKind::MatrixEffect(_) => Ok(()),
    }
}

/// Takes the lights that `gone` names out of every scene, with the values that
/// were set on them in scenes and cues: nothing is kept about a light that no
/// longer exists.
fn leave_scenes(show: &mut Show, gone: impl Fn(&Target) -> bool) {
    // A head stands for its fixture.
    let keep = |v: &SceneValue| match v.target {
        Target::Head { id, .. } => !gone(&Target::Fixture { id }),
        target => !gone(&target),
    };
    for f in &mut show.functions {
        match &mut f.kind {
            FunctionKind::Scene(s) => {
                s.members.retain(|m| !gone(m));
                s.values.retain(keep);
            }
            FunctionKind::CueList(c) => {
                for cue in &mut c.cues {
                    cue.values.retain(keep);
                }
            }
            _ => {}
        }
    }
}

/// Takes a group out of every scene, with the values set on it and on the
/// fixtures that were in the scene only through it, and its values out of the
/// cues (a cue has no lights of its own: the values set on single fixtures
/// stay). Call it while the group is still in the show.
fn leave_scenes_group(show: &mut Show, id: GroupId) {
    let light = Target::Group { id };
    for f in &mut show.functions {
        if let FunctionKind::CueList(c) = &mut f.kind {
            for cue in &mut c.cues {
                cue.values.retain(|v| v.target != light);
            }
        }
    }
    let scenes: Vec<(usize, Scene)> = show
        .functions
        .iter()
        .enumerate()
        .filter_map(|(i, f)| match &f.kind {
            FunctionKind::Scene(scene) => {
                let mut scene = remove_scene_member(show, scene, light);
                // Values on the group even if it was not listed as a member.
                scene.values.retain(|v| v.target != light);
                Some((i, scene))
            }
            _ => None,
        })
        .collect();
    for (i, scene) in scenes {
        if let Some(f) = show.functions.get_mut(i) {
            f.kind = FunctionKind::Scene(scene);
        }
    }
}

/// Holds the pan and tilt of the fixtures with position limits inside them in
/// the frames about to be sent: from whatever layer they come, and from the
/// raw channels of the Simple Desk, which are written into the frames after
/// the merge. It is the last word on the lights. A channel of one byte has no finer step than 256
/// values: its bounds are rounded inwards.
pub fn hold_position_limits(channels: &[LogicalChannel], frames: &mut [DmxFrame]) {
    for lc in channels {
        if (lc.min, lc.max) == (0, u16::MAX) || lc.coarse == NO_ADDR {
            continue;
        }
        let Some(frame) = frames.get_mut(usize::from(lc.universe)) else {
            continue;
        };
        let coarse = frame.get(usize::from(lc.coarse)).copied().unwrap_or(0);
        if lc.fine == NO_ADDR {
            let high = (lc.max >> 8) as u8;
            let low = u8::try_from((u32::from(lc.min) + 255) >> 8)
                .unwrap_or(u8::MAX)
                .min(high);
            if let Some(b) = frame.get_mut(usize::from(lc.coarse)) {
                *b = coarse.clamp(low, high);
            }
            continue;
        }
        let fine = frame.get(usize::from(lc.fine)).copied().unwrap_or(0);
        let [hi, lo] = u16::from_be_bytes([coarse, fine])
            .clamp(lc.min, lc.max)
            .to_be_bytes();
        if let Some(b) = frame.get_mut(usize::from(lc.coarse)) {
            *b = hi;
        }
        if let Some(b) = frame.get_mut(usize::from(lc.fine)) {
            *b = lo;
        }
    }
}

/// What each channel of `new` gives when no layer sets it: its default, and
/// for the pan and tilt of a fixture `old` had, where they were.
fn rest_of(new: &CompiledShow, old: &CompiledShow, rest: &[u16]) -> Vec<u16> {
    // Several heads may have a pan each: they pair up in order.
    let positions = |c: &CompiledShow| -> Vec<(FixtureId, Attribute, usize)> {
        c.channels
            .iter()
            .enumerate()
            .filter(|(_, lc)| lc.is_position())
            .filter_map(|(ch, lc)| {
                Some((c.fixtures.get(lc.fixture as usize)?.id, lc.attribute, ch))
            })
            .collect()
    };
    let mut out: Vec<u16> = new.channels.iter().map(|lc| lc.default).collect();
    let mut were: BTreeMap<(FixtureId, Attribute), VecDeque<u16>> = BTreeMap::new();
    for (id, attribute, ch) in positions(old) {
        if let Some(&v) = rest.get(ch) {
            were.entry((id, attribute)).or_default().push_back(v);
        }
    }
    for (id, attribute, ch) in positions(new) {
        let was = were.get_mut(&(id, attribute)).and_then(VecDeque::pop_front);
        if let (Some(v), Some(out)) = (was, out.get_mut(ch)) {
            *out = v;
        }
    }
    out
}

/// Notes where the pan and tilt of every light are, for when nothing sets
/// them any more: what goes out, raw channels included. A preview leaves
/// nothing behind, so what is under it counts, unless a raw channel holds the
/// light above it.
fn hold_positions(
    channels: &[LogicalChannel],
    layers: [&Layer; 4],
    preview: &Layer,
    raw: &[RawUniverse],
    merged: &[u16],
    frames: &[DmxFrame],
    rest: &mut [u16],
) {
    for (ch, lc) in channels.iter().enumerate() {
        if !lc.is_position() || lc.coarse == NO_ADDR {
            continue;
        }
        let held = raw
            .get(usize::from(lc.universe))
            .and_then(|r| r.get(usize::from(lc.coarse)))
            .is_some_and(|c| c.value.is_some() && c.release.is_none());
        let now = if preview.get(ch).is_some() && !held {
            layers.iter().rev().find_map(|l| l.get(ch))
        } else {
            frames.get(usize::from(lc.universe)).and_then(|f| {
                let coarse = f.get(usize::from(lc.coarse)).copied()?;
                let fine = match lc.fine {
                    // One byte goes out: keep the finer value it comes from,
                    // or a slow fade would never leave it.
                    NO_ADDR => merged
                        .get(ch)
                        .map(|v| v.to_be_bytes())
                        .filter(|[high, _]| *high == coarse)
                        .map_or(coarse, |[_, low]| low),
                    fine => f.get(usize::from(fine)).copied()?,
                };
                Some(u16::from_be_bytes([coarse, fine]))
            })
        };
        if let (Some(v), Some(rest)) = (now, rest.get_mut(ch)) {
            *rest = v;
        }
    }
}

/// Whether a layer (or `over`) sets a channel.
fn channel_set(ch: usize, layers: [&Layer; 4], over: &Layer) -> bool {
    over.get(ch).is_some() || layers.iter().any(|l| l.get(ch).is_some())
}

/// What a shared dimmer channel (SPEC §7.4) gives out, given whether a layer
/// sets the channel itself and the level of its virtual dimmer: a strobe,
/// open or closed value set by a layer wins (`None`: keep it) unless the
/// output must be `dark`; else the level becomes a byte of the dimmer range,
/// nothing being the closed value whatever the channel's default.
pub fn shared_dimmer(range: ShutterDimmer, set: bool, level: u16, dark: bool) -> Option<u16> {
    let byte = match (set, dark) {
        (true, false) => return None,
        (true, true) => range.dark(),
        (false, _) => range.dmx(level),
    };
    // A shared channel is 8 bit; a fine byte, if any, stays at 0.
    Some(u16::from_be_bytes([byte, 0]))
}

/// What the layers give a channel, before grand master, blackout and virtual
/// dimmers.
fn layer_value(
    lc: &LogicalChannel,
    ch: usize,
    layers: [&Layer; 4],
    over: &Layer,
    rest: &[u16],
) -> u16 {
    if let Some(v) = over.get(ch) {
        return v;
    }
    let rest = rest.get(ch).copied().unwrap_or(lc.default);
    match lc.merge {
        Merge::Htp => layers
            .iter()
            .filter_map(|l| l.get(ch))
            .max()
            .unwrap_or(rest),
        Merge::Ltp => layers.iter().rev().find_map(|l| l.get(ch)).unwrap_or(rest),
    }
}

/// Layer merge: HTP for intensity, LTP (top layer wins) for everything
/// else; what `over` sets replaces the result; then grand master and blackout;
/// then virtual dimmers. `rest` is what a channel gives when nothing sets it.
#[allow(clippy::too_many_arguments)]
pub fn merge(
    channels: &[LogicalChannel],
    layers: [&Layer; 4],
    over: &Layer,
    rest: &[u16],
    grand_master: u16,
    blackout: bool,
    merged: &mut [u16],
    frames: &mut [DmxFrame],
) {
    for (ch, (lc, out)) in channels.iter().zip(merged.iter_mut()).enumerate() {
        let v = layer_value(lc, ch, layers, over, rest);
        *out = if lc.role.is_intensity() {
            if blackout {
                0
            } else {
                scale(v, grand_master)
            }
        } else {
            v
        };
    }
    // Shared dimmer channels (SPEC §7.4), from their virtual dimmer, merged
    // and scaled above.
    let dark = blackout || grand_master == 0;
    for (ch, lc) in channels.iter().enumerate() {
        let Role::ShutterDimmer { vdim, range } = lc.role else {
            continue;
        };
        let level = merged.get(vdim as usize).copied().unwrap_or(0);
        let set = channel_set(ch, layers, over);
        if let (Some(v), Some(out)) = (shared_dimmer(range, set, level, dark), merged.get_mut(ch)) {
            *out = v;
        }
    }
    for f in frames.iter_mut() {
        f.fill(0);
    }
    for (lc, &v) in channels.iter().zip(merged.iter()) {
        if lc.coarse == NO_ADDR {
            continue;
        }
        let v = match lc.role {
            Role::Color { vdim } if vdim != NO_CHANNEL => {
                scale(v, merged.get(vdim as usize).copied().unwrap_or(u16::MAX))
            }
            _ => v,
        };
        let Some(frame) = frames.get_mut(usize::from(lc.universe)) else {
            continue;
        };
        let [hi, lo] = v.to_be_bytes();
        if let Some(b) = frame.get_mut(usize::from(lc.coarse)) {
            *b = hi;
        }
        if lc.fine != NO_ADDR {
            if let Some(b) = frame.get_mut(usize::from(lc.fine)) {
                *b = lo;
            }
        }
    }
}

/// The area a widget moves the focus of.
fn widget_area(w: &klight_model::vc::Widget) -> Result<AreaId, CommandError> {
    w.props
        .area
        .ok_or_else(|| CommandError::invalid("the widget has no area"))
}
