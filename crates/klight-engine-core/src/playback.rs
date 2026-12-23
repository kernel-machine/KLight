//! Layers and playback of functions.

use std::sync::Arc;

use klight_model::function::{ChaserAdvance, Direction, RunMode};
use klight_model::{CueFollow, FunctionId, ShufflePosition, TimeValue};

use crate::compile::{
    CompiledChaser, CompiledCollection, CompiledCueList, CompiledMatrix, CompiledMovement,
    CompiledScene, LogicalChannel, Merge, StepContent, NO_CHANNEL,
};
use crate::effects::cycle_turns;
use crate::music::{beats_to_fixed, next_boundary, on_grid, MusicClock};
use crate::shuffle::{derive_seed, shuffle_order};

/// Values set by one layer, indexed by logical channel.
#[derive(Debug, Clone, Default)]
pub struct Layer {
    pub values: Vec<u16>,
    pub set: Vec<bool>,
}

impl Layer {
    pub fn resize(&mut self, n: usize) {
        self.values.resize(n, 0);
        self.set.resize(n, false);
    }

    pub fn clear(&mut self) {
        self.set.iter_mut().for_each(|s| *s = false);
    }

    pub fn get(&self, ch: usize) -> Option<u16> {
        match self.set.get(ch) {
            Some(true) => self.values.get(ch).copied(),
            _ => None,
        }
    }

    /// Writes with the merge rule of the channel inside the layer.
    pub fn write(&mut self, ch: usize, merge: Merge, v: u16) {
        let (Some(slot), Some(set)) = (self.values.get_mut(ch), self.set.get_mut(ch)) else {
            return;
        };
        if *set && merge == Merge::Htp {
            *slot = (*slot).max(v);
        } else {
            *slot = v;
        }
        *set = true;
    }

    /// Writes another layer on top, each channel with its merge rule.
    pub fn write_layer(&mut self, other: &Layer, channels: &[LogicalChannel]) {
        for (ch, lc) in channels.iter().enumerate() {
            if let Some(v) = other.get(ch) {
                self.write(ch, lc.merge, v);
            }
        }
    }
}

/// Linear interpolation in integer arithmetic: exact at both ends and
/// monotonic in `num`.
pub fn lerp_u16(from: u16, to: u16, num: u64, den: u64) -> u16 {
    if den == 0 || num >= den {
        return to;
    }
    let from_i = i64::from(from);
    let delta = i64::from(to) - from_i;
    let num = i64::try_from(num).unwrap_or(i64::MAX);
    let den = i64::try_from(den).unwrap_or(i64::MAX);
    let v = from_i + (i128::from(delta) * i128::from(num) / i128::from(den)) as i64;
    u16::try_from(v.clamp(0, i64::from(u16::MAX))).unwrap_or(to)
}

/// Scales `v` by `level / 65535`, rounding to nearest.
pub fn scale(v: u16, level: u16) -> u16 {
    let r = (u32::from(v) * u32::from(level) + 32767) / 65535;
    u16::try_from(r).unwrap_or(u16::MAX)
}

/// One running copy of a compiled scene, with per-entry timing.
#[derive(Debug, Clone, Default)]
pub struct SceneInstance {
    pub scene: Option<Arc<CompiledScene>>,
    pub started_us: u64,
    pub released_at: Option<u64>,
    /// Scenes of one collection started together share this: among them every
    /// channel is HTP.
    together: Option<u64>,
    start: Vec<u16>,
    released: Vec<u16>,
    delay_us: Vec<u64>,
    fade_in_us: Vec<u64>,
    fade_out_us: Vec<u64>,
}

impl SceneInstance {
    /// (Re)initialises the instance, reusing its buffers.
    pub fn begin(
        &mut self,
        scene: Arc<CompiledScene>,
        now_us: u64,
        bpm: f64,
        current: &Layer,
        rest: &[u16],
    ) {
        self.start.clear();
        self.released.clear();
        self.delay_us.clear();
        self.fade_in_us.clear();
        self.fade_out_us.clear();
        for e in &scene.entries {
            let ch = e.channel as usize;
            let rest = rest.get(ch).copied().unwrap_or(0);
            self.start.push(current.get(ch).unwrap_or(rest));
            let t = scene.timing_for(e.kind);
            let spread_step = match scene.spread {
                klight_model::Spread::None => 0,
                klight_model::Spread::Linear { step } => step.to_micros(bpm) * u64::from(e.order),
                klight_model::Spread::FromCenter { step } => {
                    // |2*order - (n-1)| / 2 steps from the center.
                    let n = i64::from(e.group_len.max(1));
                    let d = (2 * i64::from(e.order) - (n - 1)).unsigned_abs();
                    step.to_micros(bpm) * d / 2
                }
            };
            self.delay_us.push(
                t.delay
                    .to_micros(bpm)
                    .saturating_add(spread_step)
                    .saturating_add(e.delay.to_micros(bpm)),
            );
            self.fade_in_us.push(t.fade_in.to_micros(bpm));
            self.fade_out_us.push(t.fade_out.to_micros(bpm));
            self.released.push(0);
        }
        self.scene = Some(scene);
        self.started_us = now_us;
        self.released_at = None;
    }

    /// Fades in over `us` whatever the scene says: the step of a chaser that
    /// plays this one inside it fades in with the fade of the outer step.
    fn set_fade_in(&mut self, us: u64) {
        self.fade_in_us.iter_mut().for_each(|f| *f = us);
    }

    /// Rebinds to a recompiled scene and skips its fades (show edited live).
    pub fn rebind(
        &mut self,
        scene: Arc<CompiledScene>,
        now_us: u64,
        bpm: f64,
        current: &Layer,
        rest: &[u16],
    ) {
        self.begin(scene, now_us, bpm, current, rest);
        self.delay_us.iter_mut().for_each(|d| *d = 0);
        self.fade_in_us.iter_mut().for_each(|d| *d = 0);
    }

    fn value_at(&self, i: usize, now_us: u64, merge: Merge, fadeable: bool) -> Option<u16> {
        let scene = self.scene.as_ref()?;
        let target = scene.entries.get(i)?.value;
        let start = *self.start.get(i)?;
        if let Some(rel) = self.released_at {
            let held = *self.released.get(i)?;
            let fade = *self.fade_out_us.get(i)?;
            let t = now_us.saturating_sub(rel);
            return match merge {
                Merge::Htp => Some(lerp_u16(held, 0, t, fade)),
                Merge::Ltp => (t < fade).then_some(held),
            };
        }
        let delay = *self.delay_us.get(i)?;
        let fade = *self.fade_in_us.get(i)?;
        let since = now_us.saturating_sub(self.started_us);
        if since < delay {
            return match merge {
                Merge::Htp => Some(0),
                Merge::Ltp => Some(start),
            };
        }
        let t = since - delay;
        Some(match merge {
            Merge::Htp => lerp_u16(0, target, t, fade),
            Merge::Ltp if fadeable => lerp_u16(start, target, t, fade),
            Merge::Ltp => target,
        })
    }

    pub fn render(&self, now_us: u64, level: u16, channels: &[LogicalChannel], layer: &mut Layer) {
        self.render_merging(now_us, level, channels, layer, None);
    }

    /// [`Self::render`], merging by `forced` instead of each channel's rule.
    fn render_merging(
        &self,
        now_us: u64,
        level: u16,
        channels: &[LogicalChannel],
        layer: &mut Layer,
        forced: Option<Merge>,
    ) {
        let Some(scene) = self.scene.as_ref() else {
            return;
        };
        for (i, e) in scene.entries.iter().enumerate() {
            let ch = e.channel as usize;
            let Some(lc) = channels.get(ch) else { continue };
            if let Some(v) = self.value_at(i, now_us, lc.merge, lc.fadeable) {
                let v = if lc.merge == Merge::Htp {
                    scale(v, level)
                } else {
                    v
                };
                layer.write(ch, forced.unwrap_or(lc.merge), v);
            }
        }
    }

    /// Starts the fade out from the current values.
    pub fn release(&mut self, now_us: u64, fade_out_us: Option<u64>, channels: &[LogicalChannel]) {
        if self.released_at.is_some() {
            return;
        }
        let Some(scene) = self.scene.clone() else {
            return;
        };
        for (i, e) in scene.entries.iter().enumerate() {
            let (merge, fadeable) = channels
                .get(e.channel as usize)
                .map_or((Merge::Ltp, false), |c| (c.merge, c.fadeable));
            let v = self.value_at(i, now_us, merge, fadeable).unwrap_or(0);
            if let Some(r) = self.released.get_mut(i) {
                *r = v;
            }
            if let (Some(f), Some(fo)) = (self.fade_out_us.get_mut(i), fade_out_us) {
                *f = fo;
            }
        }
        self.released_at = Some(now_us);
    }

    pub fn finished(&self, now_us: u64) -> bool {
        match self.released_at {
            Some(rel) => {
                let longest = self.fade_out_us.iter().copied().max().unwrap_or(0);
                now_us.saturating_sub(rel) >= longest
            }
            None => false,
        }
    }

    /// True when every fade-in has completed.
    pub fn settled(&self, now_us: u64) -> bool {
        let since = now_us.saturating_sub(self.started_us);
        self.delay_us
            .iter()
            .zip(&self.fade_in_us)
            .all(|(d, f)| since >= d.saturating_add(*f))
    }
}

/// The random order of a shuffled chaser: the steps (positions among the
/// compiled steps) of the current pass.
#[derive(Debug, Clone, Default)]
pub struct Shuffled {
    order: Vec<usize>,
    /// Place in `order`.
    at: usize,
    seed: u32,
    pass: u32,
    /// Last step of the pass before: this one does not start with it.
    after: Option<usize>,
}

impl Shuffled {
    /// A new pass: after the last of the one before.
    fn next_pass(&mut self, n: usize) {
        self.after = self.order.last().copied();
        self.pass = self.pass.wrapping_add(1);
        shuffle_order(self.seed, self.pass, n, self.after, &mut self.order);
        self.at = 0;
    }

    /// The step after the current one; a new pass at the end.
    fn forward(&mut self, n: usize) -> usize {
        if self.at + 1 < self.order.len() {
            self.at += 1;
        } else {
            self.next_pass(n);
        }
        self.order.get(self.at).copied().unwrap_or(0)
    }

    /// The step before the current one, wrapping to the end of this pass (the
    /// older passes are not kept).
    fn back(&mut self) -> usize {
        self.at = self
            .at
            .checked_sub(1)
            .unwrap_or_else(|| self.order.len().saturating_sub(1));
        self.order.get(self.at).copied().unwrap_or(0)
    }

    /// Puts the current place on `step`, if this pass has it.
    fn locate(&mut self, step: usize) {
        if let Some(at) = self.order.iter().position(|&s| s == step) {
            self.at = at;
        }
    }

    fn position(&self) -> ShufflePosition {
        let n = |v: usize| u32::try_from(v).unwrap_or(u32::MAX);
        ShufflePosition {
            seed: self.seed,
            pass: self.pass,
            at: n(self.at),
            after: self.after.map(n),
        }
    }
}

/// Where a chaser is: its step and when it began, the direction it goes in,
/// and its random order if it is shuffled.
#[derive(Debug, Clone)]
pub struct StepCursor {
    /// Position among the compiled steps.
    pub step: usize,
    pub step_start_us: u64,
    pub step_start_beat: u64,
    pub forward: bool,
    shuffled: Option<Shuffled>,
    /// The random order put aside while the chaser it was for is not
    /// shuffled, so that the next one that is does not allocate.
    spare: Option<Shuffled>,
}

impl StepCursor {
    /// At the first step of `chaser`, with the random order of its first
    /// pass if it is shuffled. The order is allocated here, once.
    pub fn new(chaser: &CompiledChaser, seed: u32, now_us: u64, beat: u64) -> StepCursor {
        let mut cursor = StepCursor::with_room(chaser.steps.len());
        cursor.reset(chaser, seed, now_us, beat);
        cursor
    }

    /// A cursor with room for the random order of `n` steps, resting until
    /// [`StepCursor::reset`].
    pub fn with_room(n: usize) -> StepCursor {
        StepCursor {
            step: 0,
            step_start_us: 0,
            step_start_beat: 0,
            forward: true,
            shuffled: None,
            spare: (n > 1).then(|| Shuffled {
                order: Vec::with_capacity(n),
                ..Shuffled::default()
            }),
        }
    }

    /// Makes room for the random order of `n` steps. Not in the tick.
    pub fn reserve(&mut self, n: usize) {
        for sh in [&mut self.shuffled, &mut self.spare].into_iter().flatten() {
            sh.order.reserve(n.saturating_sub(sh.order.len()));
        }
        if self.shuffled.is_none() && self.spare.is_none() && n > 1 {
            self.spare = Some(Shuffled {
                order: Vec::with_capacity(n),
                ..Shuffled::default()
            });
        }
    }

    /// Back to the first step of `chaser`, starting now. Allocates nothing if
    /// the room for the random order was made.
    pub fn reset(&mut self, chaser: &CompiledChaser, seed: u32, now_us: u64, beat: u64) {
        let n = chaser.steps.len();
        self.forward = chaser.direction == Direction::Forward;
        self.step = if self.forward { 0 } else { n.saturating_sub(1) };
        self.step_start_us = now_us;
        self.step_start_beat = beat;
        if chaser.shuffle {
            let mut sh = self
                .shuffled
                .take()
                .or_else(|| self.spare.take())
                .unwrap_or_default();
            sh.seed = seed;
            sh.pass = 0;
            sh.at = 0;
            sh.after = None;
            shuffle_order(seed, 0, n, None, &mut sh.order);
            self.step = sh.order.first().copied().unwrap_or(0);
            self.shuffled = Some(sh);
        } else if let Some(sh) = self.shuffled.take() {
            self.spare = Some(sh);
        }
    }

    /// Puts a restored chaser on `step`, in the random order it was in (if
    /// the state has one and the chaser is still shuffled). Not in the tick.
    pub fn restore(&mut self, chaser: &CompiledChaser, step: usize, at: Option<&ShufflePosition>) {
        self.step = step;
        let Some(at) = at.filter(|_| chaser.shuffle) else {
            return;
        };
        let n = chaser.steps.len();
        let after = at
            .after
            .and_then(|a| usize::try_from(a).ok())
            .filter(|&a| a < n);
        let mut order = Vec::with_capacity(n);
        shuffle_order(at.seed, at.pass, n, after, &mut order);
        let mut sh = Shuffled {
            order,
            at: usize::try_from(at.at).unwrap_or(0).min(n.saturating_sub(1)),
            seed: at.seed,
            pass: at.pass,
            after,
        };
        // The step wins if the saved place no longer matches.
        if sh.order.get(sh.at).copied() != Some(step) {
            sh.locate(step);
        }
        self.shuffled = Some(sh);
    }

    /// Where the random order is, to keep it in the runtime state.
    pub fn shuffle_position(&self) -> Option<ShufflePosition> {
        self.shuffled.as_ref().map(Shuffled::position)
    }

    /// Puts the cursor on `step` of the current pass, as the editor's step
    /// click does.
    fn moved_to(&mut self, step: usize) {
        self.step = step;
        if let Some(sh) = &mut self.shuffled {
            sh.locate(step);
        }
    }

    /// Sets the cursor up again for an edited chaser: the random order is
    /// rebuilt if the steps or the shuffling changed. Not in the tick.
    pub fn rebind(&mut self, chaser: &CompiledChaser, seed: u32) {
        let n = chaser.steps.len();
        self.step = self.step.min(n.saturating_sub(1));
        if !chaser.shuffle {
            self.shuffled = None;
        } else if let Some(sh) = &mut self.shuffled {
            if sh.order.len() != n {
                shuffle_order(
                    sh.seed,
                    sh.pass,
                    n,
                    sh.after.filter(|&a| a < n),
                    &mut sh.order,
                );
                sh.at = 0;
                sh.locate(self.step);
            }
        } else {
            let mut order = Vec::with_capacity(n);
            shuffle_order(seed, 0, n, None, &mut order);
            let mut sh = Shuffled {
                order,
                at: 0,
                seed,
                pass: 0,
                after: None,
            };
            sh.locate(self.step);
            self.shuffled = Some(sh);
        }
    }

    /// A step on or back by hand. Shuffled chasers always loop; the others
    /// wrap only in a loop run mode and otherwise stay on their first or
    /// last step (`None`).
    fn by_hand(&mut self, chaser: &CompiledChaser, forward: bool) -> Option<usize> {
        let n = chaser.steps.len();
        let next = if let Some(sh) = &mut self.shuffled {
            Some(if forward { sh.forward(n) } else { sh.back() })
        } else {
            let wraps = chaser.run_mode == RunMode::Loop;
            if forward {
                if self.step + 1 < n {
                    Some(self.step + 1)
                } else {
                    wraps.then_some(0)
                }
            } else {
                self.step
                    .checked_sub(1)
                    .or_else(|| wraps.then(|| n.saturating_sub(1)))
            }
        };
        if let Some(step) = next {
            self.step = step;
        }
        next
    }
}

/// A change by hand waiting for its beat (SPEC §7.5, *on beat*).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pending {
    /// Go to the step first (position among the compiled steps).
    goto: Option<usize>,
    /// Then this many steps on (negative: back).
    delta: i32,
    /// The change is armed: it takes place at `at_beat`, a beat of the show.
    armed: bool,
    at_beat: u64,
}

/// The chaser that plays inside the current step of a chaser whose step is a
/// chaser. Kept allocated from the start of the outer one, so that entering
/// such a step allocates nothing.
#[derive(Debug, Clone)]
pub struct InnerChaser {
    /// The current step of the outer chaser is a chaser, and it is playing.
    active: bool,
    /// A single shot that has gone through its steps: dark until the outer
    /// chaser moves on.
    ended: bool,
    chaser: Option<Arc<CompiledChaser>>,
    cur: StepCursor,
    /// Times one was entered: part of the seed of its random order.
    entries: u32,
}

#[derive(Debug, Clone)]
pub struct ChaserState {
    pub chaser: Arc<CompiledChaser>,
    pub cur: StepCursor,
    pub pending: Pending,
    pub inner: InnerChaser,
    /// Seed of this playback (the inner chasers' orders come from it).
    seed: u32,
}

impl ChaserState {
    pub fn new(chaser: Arc<CompiledChaser>, cur: StepCursor, seed: u32) -> ChaserState {
        let room = chaser.max_inner_steps;
        ChaserState {
            chaser,
            cur,
            pending: Pending::default(),
            inner: InnerChaser {
                active: false,
                ended: false,
                chaser: None,
                cur: StepCursor::with_room(room),
                entries: 0,
            },
            seed,
        }
    }

    /// Makes room for the longest chaser among the steps (a live edit).
    pub fn reserve_inner(&mut self, steps: usize) {
        self.inner.cur.reserve(steps);
    }

    /// Whether an inner chaser plays now.
    fn inner_playing(&self) -> bool {
        self.inner.active && !self.inner.ended
    }

    /// The step the inner chaser is on, if one plays.
    pub fn inner_step(&self) -> Option<usize> {
        self.inner_playing().then_some(self.inner.cur.step)
    }

    /// What plays now, at the bottom: the step of the inner chaser if the
    /// current step is a chaser, else the current step.
    pub fn current_content(&self) -> Option<&StepContent> {
        let outer = &self.chaser.steps.get(self.cur.step)?.content;
        match outer {
            StepContent::Chaser(_) => {
                if !self.inner_playing() {
                    return None;
                }
                let inner = self.inner.chaser.as_ref()?;
                inner.steps.get(self.inner.cur.step).map(|s| &s.content)
            }
            other => Some(other),
        }
    }

    /// When the step that plays (see [`ChaserState::current_content`]) began:
    /// time and beat, on the playback's clock.
    pub fn current_start(&self) -> (u64, u64) {
        let outer_chaser = matches!(
            self.chaser.steps.get(self.cur.step).map(|s| &s.content),
            Some(StepContent::Chaser(_))
        );
        if outer_chaser && self.inner_playing() {
            (self.inner.cur.step_start_us, self.inner.cur.step_start_beat)
        } else {
            (self.cur.step_start_us, self.cur.step_start_beat)
        }
    }

    /// Arms a change by hand for the next multiple of `len` beats of the
    /// show: presses add up, a go to replaces what was waiting.
    fn arm(&mut self, len: u64, show_beat: u64, goto: Option<usize>, delta: i32) {
        let p = &mut self.pending;
        if !p.armed {
            *p = Pending {
                at_beat: next_boundary(show_beat, len),
                armed: true,
                ..Pending::default()
            };
        }
        if goto.is_some() {
            p.goto = goto;
            p.delta = 0;
        }
        p.delta = p
            .delta
            .saturating_add(delta)
            .clamp(-MAX_PENDING, MAX_PENDING);
    }
}

/// Presses that can add up while a change waits for its beat.
const MAX_PENDING: i32 = 1024;

#[derive(Debug, Clone)]
pub struct CueState {
    pub list: Arc<CompiledCueList>,
    pub current: Option<usize>,
    pub cue_started_us: u64,
}

#[derive(Debug, Clone)]
pub enum PlaybackKind {
    Scene(Arc<CompiledScene>),
    /// Boxed: it carries the chaser playing inside its step, and is much
    /// larger than the others.
    Chaser(Box<ChaserState>),
    CueList(CueState),
    Movement(Arc<CompiledMovement>),
    Matrix(Arc<CompiledMatrix>),
    Collection(Arc<CompiledCollection>),
}

#[derive(Debug, Clone)]
pub struct Playback {
    pub id: FunctionId,
    pub level: u16,
    /// Activation order: later playbacks win LTP.
    pub order: u64,
    pub kind: PlaybackKind,
    pub instances: Vec<SceneInstance>,
    pub stopping: bool,
    pub started_us: u64,
    pub started_beat: u64,
    /// Its own clock: speed and pause. Every time it keeps (starts of
    /// instances, steps, cues, effect cycles, `effect_until`) is on it.
    pub clock: FnClock,
    /// Times scenes of a collection were started together.
    pub groups: u64,
    /// A movement or matrix effect stopped with a fade out: when it ends.
    pub effect_until: Option<u64>,
}

/// Where a step or a cycle that begins on `beat` starts counting: on the
/// beat grid if it is timed in beats (SPEC §8.4), right there otherwise.
fn beat_origin(time: TimeValue, beat: u64) -> u64 {
    match time {
        TimeValue::Beats(b) => on_grid(beat, beats_to_fixed(b)),
        TimeValue::Ms(_) => beat,
    }
}

/// Speed 1 of a function clock, in fixed point: powers of two are exact.
pub const SPEED_ONE: u64 = 1 << 16;
pub use klight_model::vc::{SPEED_MAX, SPEED_MIN};

/// Fixed point rate of a speed; `None` outside the accepted range.
pub fn speed_rate(speed: f32) -> Option<u64> {
    if !speed.is_finite() || !(SPEED_MIN..=SPEED_MAX).contains(&speed) {
        return None;
    }
    // In range, so positive and far below u64::MAX.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rate = (f64::from(speed) * SPEED_ONE as f64).round() as u64;
    Some(rate.max(1))
}

/// The clock of one running function: the show clock run at its speed,
/// stopped while it is paused. A new one is the show clock itself until its
/// speed changes or it is paused; a change starts it again from where it is,
/// so nothing jumps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FnClock {
    real_us: u64,
    real_beat: u64,
    virt_us: u64,
    virt_beat: u64,
    rate: u64,
    paused: bool,
}

impl FnClock {
    /// The show clock.
    pub const SHOW: FnClock = FnClock {
        real_us: 0,
        real_beat: 0,
        virt_us: 0,
        virt_beat: 0,
        rate: SPEED_ONE,
        paused: false,
    };

    /// True while it reads exactly the show clock.
    fn is_show(&self) -> bool {
        !self.paused
            && self.rate == SPEED_ONE
            && self.real_us == self.virt_us
            && self.real_beat == self.virt_beat
    }

    fn scale(&self, d: u64) -> u64 {
        u64::try_from((u128::from(d) * u128::from(self.rate)) >> 16).unwrap_or(u64::MAX)
    }

    fn unscale(&self, d: u64) -> u64 {
        u64::try_from((u128::from(d) << 16) / u128::from(self.rate.max(1))).unwrap_or(u64::MAX)
    }

    /// Its time at the show time `now_us`.
    pub fn us(&self, now_us: u64) -> u64 {
        if self.paused {
            return self.virt_us;
        }
        if self.is_show() {
            return now_us;
        }
        self.virt_us
            .saturating_add(self.scale(now_us.saturating_sub(self.real_us)))
    }

    /// Its beat position at the show time `now_us`.
    pub fn beat(&self, now_us: u64, music: &MusicClock) -> u64 {
        if self.paused {
            return self.virt_beat;
        }
        if self.is_show() {
            return music.beat_at(now_us);
        }
        self.virt_beat
            .saturating_add(self.scale(music.beat_at(now_us).saturating_sub(self.real_beat)))
    }

    /// Its beat position at `t_us`, a time of this clock.
    pub fn beat_at(&self, t_us: u64, music: &MusicClock) -> u64 {
        if self.is_show() {
            return music.beat_at(t_us);
        }
        if t_us >= self.virt_us {
            let real = self
                .real_us
                .saturating_add(self.unscale(t_us - self.virt_us));
            self.virt_beat
                .saturating_add(self.scale(music.beat_at(real).saturating_sub(self.real_beat)))
        } else {
            let real = self
                .real_us
                .saturating_sub(self.unscale(self.virt_us - t_us));
            self.virt_beat
                .saturating_sub(self.scale(self.real_beat.saturating_sub(music.beat_at(real))))
        }
    }

    /// Starts again from where it is at the show time `now_us`.
    fn rebase(&mut self, now_us: u64, music: &MusicClock) {
        self.virt_us = self.us(now_us);
        self.virt_beat = self.beat(now_us, music);
        self.real_us = now_us;
        self.real_beat = music.beat_at(now_us);
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn set_paused(&mut self, paused: bool, now_us: u64, music: &MusicClock) {
        if paused != self.paused {
            self.rebase(now_us, music);
            self.paused = paused;
        }
    }

    /// The speed as a factor.
    pub fn speed(&self) -> f32 {
        // At most 16 << 16: exact in f32.
        #[allow(clippy::cast_precision_loss)]
        let speed = self.rate as f32 / SPEED_ONE as f32;
        speed
    }

    pub fn rate(&self) -> u64 {
        self.rate
    }

    pub fn set_rate(&mut self, rate: u64, now_us: u64, music: &MusicClock) {
        let rate = rate.max(1);
        if rate != self.rate {
            self.rebase(now_us, music);
            self.rate = rate;
        }
    }
}

/// Context handed to playback updates. The engine hands the show time; each
/// playback reads it on its own clock (`local`).
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub now_us: u64,
    pub music: &'a MusicClock,
    pub base: &'a Layer,
    pub channels: &'a [LogicalChannel],
    /// What each channel gives when no layer sets it.
    pub rest: &'a [u16],
    /// The show time, also once `now_us` is on a playback's clock.
    pub real_us: u64,
    pub clock: FnClock,
    pub local: bool,
}

impl<'a> Ctx<'a> {
    pub fn new(
        now_us: u64,
        music: &'a MusicClock,
        base: &'a Layer,
        channels: &'a [LogicalChannel],
        rest: &'a [u16],
    ) -> Self {
        Ctx {
            now_us,
            music,
            base,
            channels,
            rest,
            real_us: now_us,
            clock: FnClock::SHOW,
            local: false,
        }
    }

    /// Beat position at `t_us`, a time of this context's clock.
    pub fn beat_at(&self, t_us: u64) -> u64 {
        self.clock.beat_at(t_us, self.music)
    }
}

impl Playback {
    pub fn position(&self) -> Option<u32> {
        match &self.kind {
            // The step's place in the show, as the screens list it.
            PlaybackKind::Chaser(c) => c
                .chaser
                .steps
                .get(c.cur.step)
                .and_then(|s| u32::try_from(s.index).ok()),
            PlaybackKind::CueList(c) => c.current.and_then(|i| u32::try_from(i).ok()),
            _ => None,
        }
    }

    /// Adds the functions played inside this one: the current step of a
    /// chaser, the members of a collection, itself or as a step.
    pub fn playing(&self, out: &mut Vec<FunctionId>) {
        match &self.kind {
            PlaybackKind::Chaser(c) => {
                if let Some(step) = c.chaser.steps.get(c.cur.step) {
                    out.push(step.source);
                    if let StepContent::Collection(col) = &step.content {
                        out.extend_from_slice(&col.members);
                    }
                    // A chaser step plays the chaser's own step inside it.
                    if let StepContent::Chaser(_) = &step.content {
                        let inner = c.inner.chaser.as_ref().filter(|_| c.inner_playing());
                        if let Some(is) = inner.and_then(|ic| ic.steps.get(c.inner.cur.step)) {
                            out.push(is.source);
                            if let StepContent::Collection(col) = &is.content {
                                out.extend_from_slice(&col.members);
                            }
                        }
                    }
                }
            }
            PlaybackKind::Collection(c) => out.extend_from_slice(&c.members),
            _ => {}
        }
    }

    /// Time used to render, on its clock: frozen while paused.
    pub fn render_time(&self, now_us: u64) -> u64 {
        self.clock.us(now_us)
    }

    /// Beat position used to render, on its clock: frozen while paused.
    pub fn render_beat(&self, now_us: u64, music: &MusicClock) -> u64 {
        self.clock.beat(now_us, music)
    }

    /// The context read on this playback's clock.
    fn local<'a>(&self, ctx: &Ctx<'a>) -> Ctx<'a> {
        if ctx.local {
            return *ctx;
        }
        Ctx {
            now_us: self.clock.us(ctx.now_us),
            clock: self.clock,
            local: true,
            ..*ctx
        }
    }

    /// Sets the speed from the show time `now_us` on, without a jump.
    pub fn set_rate(&mut self, rate: u64, now_us: u64, music: &MusicClock) {
        self.clock.set_rate(rate, now_us, music);
    }

    /// Takes the pause off, if any, so that what follows (a stop, a step or
    /// cue change) starts from where it was frozen. Its time does not move,
    /// so the local `now_us` still holds.
    fn resume(&mut self, ctx: &Ctx<'_>) {
        self.clock.set_paused(false, ctx.real_us, ctx.music);
    }

    fn spawn(&mut self, pool: &mut Vec<SceneInstance>, scene: Arc<CompiledScene>, ctx: &Ctx<'_>) {
        self.spawn_fading(pool, scene, None, ctx);
    }

    /// Starts a scene, fading in over `fade_in_us` if that is given.
    fn spawn_fading(
        &mut self,
        pool: &mut Vec<SceneInstance>,
        scene: Arc<CompiledScene>,
        fade_in_us: Option<u64>,
        ctx: &Ctx<'_>,
    ) {
        let mut inst = pool.pop().unwrap_or_default();
        inst.begin(scene, ctx.now_us, ctx.music.bpm(), ctx.base, ctx.rest);
        if let Some(us) = fade_in_us {
            inst.set_fade_in(us);
        }
        inst.together = None;
        self.instances.push(inst);
    }

    /// Starts the scenes of a collection, merged HTP among themselves.
    fn spawn_together(
        &mut self,
        pool: &mut Vec<SceneInstance>,
        scenes: &[Arc<CompiledScene>],
        fade_in_us: Option<u64>,
        ctx: &Ctx<'_>,
    ) {
        self.groups += 1;
        for scene in scenes {
            self.spawn_fading(pool, scene.clone(), fade_in_us, ctx);
            if let Some(inst) = self.instances.last_mut() {
                inst.together = Some(self.groups);
            }
        }
    }

    /// Starts what a chaser step plays, the step fading in over `fade_us`
    /// (only a chaser step uses it: a scene has its fade in its timing).
    /// Effects need nothing: they are rendered from the current step. When
    /// the step is a chaser, `keep` is the step of it to go on from.
    fn enter_step(
        &mut self,
        pool: &mut Vec<SceneInstance>,
        content: &StepContent,
        fade_us: u64,
        keep: Option<usize>,
        ctx: &Ctx<'_>,
    ) {
        if let PlaybackKind::Chaser(state) = &mut self.kind {
            state.inner.active = false;
            state.inner.ended = false;
        }
        match content {
            StepContent::Chaser(inner) => self.enter_inner(pool, inner, fade_us, keep, ctx),
            other => self.spawn_content(pool, other, None, ctx),
        }
    }

    /// Starts the scenes of a step that is not a chaser.
    fn spawn_content(
        &mut self,
        pool: &mut Vec<SceneInstance>,
        content: &StepContent,
        fade_in_us: Option<u64>,
        ctx: &Ctx<'_>,
    ) {
        match content {
            StepContent::Scene(s) => self.spawn_fading(pool, s.clone(), fade_in_us, ctx),
            StepContent::Collection(c) => self.spawn_together(pool, &c.scenes, fade_in_us, ctx),
            // Rendered from the current step. A chaser has none inside it.
            StepContent::Movement(_) | StepContent::Matrix(_) | StepContent::Chaser(_) => {}
        }
    }

    /// Starts a chaser inside the current step: from its first step (or from
    /// `keep`, clamped), which fades in over `fade_us`.
    fn enter_inner(
        &mut self,
        pool: &mut Vec<SceneInstance>,
        inner: &Arc<CompiledChaser>,
        fade_us: u64,
        keep: Option<usize>,
        ctx: &Ctx<'_>,
    ) {
        let PlaybackKind::Chaser(state) = &mut self.kind else {
            return;
        };
        state.inner.entries = state.inner.entries.wrapping_add(1);
        let seed = derive_seed(state.seed, state.inner.entries);
        let beat = ctx.beat_at(ctx.now_us);
        state.inner.cur.reset(inner, seed, ctx.now_us, beat);
        if let Some(step) = keep {
            state
                .inner
                .cur
                .moved_to(step.min(inner.steps.len().saturating_sub(1)));
        }
        state.inner.chaser = Some(Arc::clone(inner));
        state.inner.active = true;
        state.inner.ended = false;
        let Some(first) = inner.steps.get(state.inner.cur.step) else {
            return;
        };
        state.inner.cur.step_start_beat = beat_origin(first.hold, beat);
        self.spawn_content(pool, &first.content, Some(fade_us), ctx);
    }

    /// Replaces what is playing with `content`, without fading it in (show
    /// edited live, or restored).
    pub fn show_now(
        &mut self,
        pool: &mut Vec<SceneInstance>,
        content: &StepContent,
        ctx: &Ctx<'_>,
    ) {
        self.show_now_keeping(pool, content, None, ctx);
    }

    /// As [`Playback::show_now`]; when `content` is a chaser, it goes on from
    /// its step `keep` (clamped).
    pub fn show_now_keeping(
        &mut self,
        pool: &mut Vec<SceneInstance>,
        content: &StepContent,
        keep: Option<usize>,
        ctx: &Ctx<'_>,
    ) {
        let ctx = &self.local(ctx);
        pool.append(&mut self.instances);
        self.enter_step(pool, content, 0, keep, ctx);
        self.snap(ctx);
    }

    /// Skips the fades of everything playing.
    pub fn snap(&mut self, ctx: &Ctx<'_>) {
        let ctx = &self.local(ctx);
        for inst in &mut self.instances {
            if let Some(scene) = inst.scene.clone() {
                inst.rebind(scene, ctx.now_us, ctx.music.bpm(), ctx.base, ctx.rest);
            }
        }
    }

    fn release_all(&mut self, ctx: &Ctx<'_>, fade_out: Option<u64>) {
        for i in &mut self.instances {
            i.release(ctx.now_us, fade_out, ctx.channels);
        }
    }

    /// Called right after activation.
    pub fn start(&mut self, pool: &mut Vec<SceneInstance>, ctx: &Ctx<'_>) {
        let ctx = &self.local(ctx);
        match &mut self.kind {
            PlaybackKind::Scene(s) => {
                let s = s.clone();
                self.spawn(pool, s, ctx);
            }
            PlaybackKind::Chaser(state) => {
                let first = state.cur.step;
                state.cur.forward = state.chaser.direction == Direction::Forward;
                state.cur.step_start_us = ctx.now_us;
                let beat = ctx.beat_at(ctx.now_us);
                state.cur.step_start_beat = beat;
                if let Some(step) = state.chaser.steps.get(first) {
                    state.cur.step_start_beat = beat_origin(step.hold, beat);
                    let content = step.content.clone();
                    let fade = step.fade.to_micros(ctx.music.bpm());
                    self.enter_step(pool, &content, fade, None, ctx);
                }
            }
            PlaybackKind::CueList(_) => {
                self.cue_go(pool, ctx);
            }
            PlaybackKind::Movement(_) | PlaybackKind::Matrix(_) => {
                if let Some((period, _, _)) = self.effect_timing() {
                    self.started_beat = beat_origin(period, ctx.beat_at(ctx.now_us));
                }
            }
            PlaybackKind::Collection(c) => {
                let c = c.clone();
                self.spawn_together(pool, &c.scenes, None, ctx);
            }
        }
    }

    /// Stops with fades; returns true if the playback can be removed immediately.
    pub fn stop(&mut self, ctx: &Ctx<'_>) -> bool {
        let ctx = &self.local(ctx);
        // Frozen, its fades would never end.
        self.resume(ctx);
        self.stopping = true;
        self.release_all(ctx, None);
        // An effect may fade out first; otherwise it has nothing to fade.
        if let Some((_, _, fade_out)) = self.effect_timing() {
            let out = fade_out.to_micros(ctx.music.bpm());
            if out == 0 {
                return true;
            }
            self.effect_until = Some(ctx.now_us.saturating_add(out));
            return false;
        }
        matches!(self.kind, PlaybackKind::Collection(_)) && self.instances.is_empty()
    }

    /// Cycle, run mode and fade out of a movement or matrix effect played on
    /// its own.
    pub fn effect_timing(&self) -> Option<(TimeValue, RunMode, TimeValue)> {
        match &self.kind {
            PlaybackKind::Movement(m) => {
                Some((m.effect.period, m.effect.run_mode, m.effect.fade_out))
            }
            PlaybackKind::Matrix(m) => Some((m.cycle(), m.effect.run_mode, m.effect.fade_out)),
            _ => None,
        }
    }

    pub fn cue_go(&mut self, pool: &mut Vec<SceneInstance>, ctx: &Ctx<'_>) {
        let ctx = &self.local(ctx);
        let PlaybackKind::CueList(state) = &mut self.kind else {
            return;
        };
        let next = state.current.map_or(0, |c| c + 1);
        let Some(cue) = state.list.cues.get(next) else {
            return;
        };
        let scene = cue.scene.clone();
        state.current = Some(next);
        state.cue_started_us = ctx.now_us;
        self.go_to_scene(pool, scene, ctx);
    }

    pub fn cue_back(&mut self, pool: &mut Vec<SceneInstance>, ctx: &Ctx<'_>) {
        let ctx = &self.local(ctx);
        let PlaybackKind::CueList(state) = &mut self.kind else {
            return;
        };
        let Some(prev) = state.current.and_then(|c| c.checked_sub(1)) else {
            return;
        };
        let Some(cue) = state.list.cues.get(prev) else {
            return;
        };
        let scene = cue.scene.clone();
        state.current = Some(prev);
        state.cue_started_us = ctx.now_us;
        self.go_to_scene(pool, scene, ctx);
    }

    pub fn cue_goto(&mut self, pool: &mut Vec<SceneInstance>, ctx: &Ctx<'_>, index: usize) -> bool {
        let ctx = &self.local(ctx);
        let PlaybackKind::CueList(state) = &mut self.kind else {
            return false;
        };
        let Some(cue) = state.list.cues.get(index) else {
            return false;
        };
        let scene = cue.scene.clone();
        state.current = Some(index);
        state.cue_started_us = ctx.now_us;
        self.go_to_scene(pool, scene, ctx);
        true
    }

    /// Jumps a chaser to the step at `index` in the show's list (a step whose
    /// function cannot be played is not there). It fades in with its own fade
    /// and lasts its full hold from now. False if there is no such step.
    pub fn chaser_goto(
        &mut self,
        pool: &mut Vec<SceneInstance>,
        ctx: &Ctx<'_>,
        index: usize,
        immediate: bool,
    ) -> bool {
        let show = ctx;
        let ctx = &self.local(ctx);
        let PlaybackKind::Chaser(state) = &mut self.kind else {
            return false;
        };
        let Some(pos) = state.chaser.steps.iter().position(|s| s.index == index) else {
            return false;
        };
        match state.chaser.quantize {
            Some(len) if !immediate => {
                let beat = show.music.beat_at(show.real_us);
                state.arm(len, beat, Some(pos), 0);
                true
            }
            _ => self.chaser_enter(pool, ctx, pos),
        }
    }

    /// Moves a chaser one step on or back, in the order of its list. It wraps
    /// only when it loops; otherwise it stays on its first or last step. A
    /// paused chaser resumes either way. False if this is not a chaser.
    pub fn chaser_step(
        &mut self,
        pool: &mut Vec<SceneInstance>,
        ctx: &Ctx<'_>,
        forward: bool,
    ) -> bool {
        let show = ctx;
        let ctx = &self.local(ctx);
        let PlaybackKind::Chaser(state) = &mut self.kind else {
            return false;
        };
        if let Some(len) = state.chaser.quantize {
            let beat = show.music.beat_at(show.real_us);
            state.arm(len, beat, None, if forward { 1 } else { -1 });
            return true;
        }
        let next = state.cur.by_hand(&state.chaser, forward);
        match next {
            Some(pos) => {
                self.chaser_enter(pool, ctx, pos);
            }
            None => self.resume(ctx),
        }
        true
    }

    /// A change by hand is armed, waiting for its beat.
    pub fn has_pending(&self) -> bool {
        matches!(&self.kind, PlaybackKind::Chaser(c) if c.pending.armed)
    }

    /// Takes the armed change by hand once the beat of the show it waits for
    /// is there, also while the chaser is paused (it resumes, as for a change
    /// at once). True if the step changed.
    fn apply_pending(&mut self, pool: &mut Vec<SceneInstance>, ctx: &Ctx<'_>) -> bool {
        let PlaybackKind::Chaser(state) = &mut self.kind else {
            return false;
        };
        let p = state.pending;
        if !p.armed || ctx.music.beat_at(ctx.real_us) < p.at_beat {
            return false;
        }
        state.pending = Pending::default();
        let chaser = Arc::clone(&state.chaser);
        let cur = &mut state.cur;
        // A step gone to can have been removed by an edit while it waited.
        let goto = p.goto.filter(|&pos| pos < chaser.steps.len());
        if let Some(pos) = goto {
            cur.moved_to(pos);
        }
        let forward = p.delta >= 0;
        let mut moved = goto.is_some();
        for _ in 0..p.delta.unsigned_abs() {
            if cur.by_hand(&chaser, forward).is_none() {
                break;
            }
            moved = true;
        }
        let target = cur.step;
        // Nothing to do: Next then Previous, or the end of a single shot.
        if !moved {
            self.resume(ctx);
            return false;
        }
        self.chaser_enter(pool, ctx, target)
    }

    /// Plays the step at `pos` of the chaser from now, with its own fade.
    fn chaser_enter(&mut self, pool: &mut Vec<SceneInstance>, ctx: &Ctx<'_>, pos: usize) -> bool {
        // The step it leaves fades out from where it was frozen.
        self.resume(ctx);
        let PlaybackKind::Chaser(state) = &mut self.kind else {
            return false;
        };
        let Some(step) = state.chaser.steps.get(pos) else {
            return false;
        };
        let content = step.content.clone();
        let fade = step.fade.to_micros(ctx.music.bpm());
        let start = beat_origin(step.hold, ctx.beat_at(ctx.now_us));
        state.cur.moved_to(pos);
        state.cur.step_start_us = ctx.now_us;
        state.cur.step_start_beat = start;
        self.release_all(ctx, Some(fade));
        self.enter_step(pool, &content, fade, None, ctx);
        true
    }

    fn go_to_scene(
        &mut self,
        pool: &mut Vec<SceneInstance>,
        scene: Arc<CompiledScene>,
        ctx: &Ctx<'_>,
    ) {
        // The cue it leaves fades out from where it was frozen.
        self.resume(ctx);
        // The incoming cue's fade-out time is the down time of the outgoing one.
        let down = scene
            .timing_for(klight_model::AttributeKind::Intensity)
            .fade_out
            .to_micros(ctx.music.bpm());
        self.release_all(ctx, Some(down));
        self.spawn(pool, scene, ctx);
    }

    /// Pauses, or resumes where it stopped: its clock stops at the show time
    /// `now_us` and goes on from there (in beats from the beat it was paused
    /// on, whatever the tempo did meanwhile).
    pub fn toggle_pause(&mut self, now_us: u64, music: &MusicClock) {
        let paused = !self.clock.is_paused();
        self.clock.set_paused(paused, now_us, music);
    }

    /// Advances time-based behaviour. Returns true when the discrete state
    /// changed (step/cue change, end).
    pub fn advance(&mut self, pool: &mut Vec<SceneInstance>, ctx: &Ctx<'_>) -> bool {
        let ctx = &self.local(ctx);
        let mut changed = false;
        // A single shot effect stops after one cycle; a fade out ends.
        if let Some((period, RunMode::SingleShot, _)) = self.effect_timing() {
            if !self.stopping
                && cycle_turns(
                    period,
                    self.started_us,
                    self.started_beat,
                    ctx.now_us,
                    ctx.beat_at(ctx.now_us),
                ) >= 1.0
            {
                self.stop(ctx);
                changed = true;
            }
        }
        if self.stopping && self.effect_until.is_some_and(|until| ctx.now_us >= until) {
            self.effect_until = None;
            changed = true;
        }
        if !self.stopping {
            changed |= self.apply_pending(pool, ctx);
        }
        if !self.clock.is_paused() && !self.stopping {
            changed |= match &self.kind {
                PlaybackKind::Chaser(_) => self.advance_chaser(pool, ctx),
                PlaybackKind::CueList(state) => {
                    let auto = state
                        .current
                        .and_then(|c| state.list.cues.get(c))
                        .and_then(|cue| match cue.follow {
                            CueFollow::Auto { after } => Some(after.to_micros(ctx.music.bpm())),
                            CueFollow::Manual => None,
                        });
                    let has_next = state.current.map_or(0, |c| c + 1) < state.list.cues.len();
                    match auto {
                        Some(after)
                            if has_next
                                && ctx.now_us.saturating_sub(state.cue_started_us) >= after =>
                        {
                            self.cue_go(pool, ctx);
                            true
                        }
                        _ => false,
                    }
                }
                _ => false,
            };
        }
        // Retire finished instances (buffers go back to the pool).
        let now = ctx.now_us;
        let mut i = 0;
        while i < self.instances.len() {
            if self.instances.get(i).is_some_and(|inst| inst.finished(now)) {
                // `remove` keeps the order: newer instances stay last (LTP).
                let inst = self.instances.remove(i);
                pool.push(inst);
            } else {
                i += 1;
            }
        }
        changed
    }

    fn advance_chaser(&mut self, pool: &mut Vec<SceneInstance>, ctx: &Ctx<'_>) -> bool {
        let mut changed = false;
        let PlaybackKind::Chaser(state) = &mut self.kind else {
            return false;
        };
        // A counted reference, not a copy: the cursor is borrowed beside it.
        let chaser = Arc::clone(&state.chaser);
        match advance_cursor(&chaser, &mut state.cur, ctx) {
            Move::Stay => {}
            Move::To(next) => {
                changed = true;
                if let Some(step) = chaser.steps.get(next) {
                    let content = step.content.clone();
                    let fade = step.fade.to_micros(ctx.music.bpm());
                    self.release_all(ctx, Some(fade));
                    self.enter_step(pool, &content, fade, None, ctx);
                }
            }
            Move::End => {
                self.stopping = true;
                self.release_all(ctx, None);
                return true;
            }
        }
        changed | self.advance_inner(pool, ctx)
    }

    /// The chaser inside the current step goes on by itself.
    fn advance_inner(&mut self, pool: &mut Vec<SceneInstance>, ctx: &Ctx<'_>) -> bool {
        let PlaybackKind::Chaser(state) = &mut self.kind else {
            return false;
        };
        if !state.inner_playing() {
            return false;
        }
        let Some(inner) = state.inner.chaser.clone() else {
            return false;
        };
        match advance_cursor(&inner, &mut state.inner.cur, ctx) {
            Move::Stay => false,
            Move::To(next) => {
                if let Some(step) = inner.steps.get(next) {
                    let content = step.content.clone();
                    let fade = step.fade.to_micros(ctx.music.bpm());
                    self.release_all(ctx, Some(fade));
                    self.spawn_content(pool, &content, None, ctx);
                }
                true
            }
            Move::End => {
                state.inner.ended = true;
                self.release_all(ctx, None);
                true
            }
        }
    }

    /// Renders scene instances into the base layer. `mix` is a work layer to
    /// merge the scenes of a collection.
    pub fn render_base(
        &self,
        now_us: u64,
        channels: &[LogicalChannel],
        layer: &mut Layer,
        mix: &mut Layer,
    ) {
        let t = self.render_time(now_us);
        let mut insts = self.instances.iter().peekable();
        while let Some(inst) = insts.next() {
            let Some(group) = inst.together else {
                inst.render(t, self.level, channels, layer);
                continue;
            };
            // The highest value of the group, then merged like any scene.
            mix.clear();
            let mut next = Some(inst);
            while let Some(i) = next {
                i.render_merging(t, self.level, channels, mix, Some(Merge::Htp));
                next = insts.next_if(|i| i.together == Some(group));
            }
            layer.write_layer(mix, channels);
        }
    }

    pub fn is_done(&self) -> bool {
        self.stopping && self.instances.is_empty() && self.effect_until.is_none()
    }
}

/// Unused-channel guard used by effects.
/// What a chaser does when it is time to leave its step.
enum Move {
    /// Not yet (or never: it is by hand).
    Stay,
    /// To this step (the cursor is already there).
    To(usize),
    /// A single shot that has gone through its steps.
    End,
}

/// Moves a chaser on by itself when the hold of its step is up: the one of
/// the playback and the one inside its current step alike.
fn advance_cursor(chaser: &CompiledChaser, cur: &mut StepCursor, ctx: &Ctx<'_>) -> Move {
    if chaser.advance == ChaserAdvance::Manual {
        return Move::Stay;
    }
    let n = chaser.steps.len();
    let Some(step) = chaser.steps.get(cur.step) else {
        return Move::Stay;
    };
    let (due, beat_based) = match step.hold {
        TimeValue::Ms(ms) => (
            ctx.now_us >= cur.step_start_us.saturating_add(u64::from(ms) * 1000),
            false,
        ),
        TimeValue::Beats(b) => {
            let len = beats_to_fixed(b);
            (
                ctx.beat_at(ctx.now_us) >= cur.step_start_beat.saturating_add(len),
                true,
            )
        }
    };
    if !due {
        return Move::Stay;
    }
    // Shuffled: always loops, in the random order.
    let next = if let Some(sh) = &mut cur.shuffled {
        Some(sh.forward(n))
    } else {
        match (chaser.run_mode, cur.forward) {
            (RunMode::Loop, true) => Some((cur.step + 1) % n.max(1)),
            (RunMode::Loop, false) => Some(cur.step.checked_sub(1).unwrap_or(n.saturating_sub(1))),
            (RunMode::SingleShot, true) => (cur.step + 1 < n).then_some(cur.step + 1),
            (RunMode::SingleShot, false) => cur.step.checked_sub(1),
            (RunMode::PingPong, fwd) => {
                if n <= 1 {
                    Some(0)
                } else if fwd && cur.step + 1 >= n {
                    cur.forward = false;
                    Some(cur.step - 1)
                } else if !fwd && cur.step == 0 {
                    cur.forward = true;
                    Some(1)
                } else if fwd {
                    Some(cur.step + 1)
                } else {
                    Some(cur.step - 1)
                }
            }
        }
    };
    // Next boundary is computed from the previous one: no drift.
    if beat_based {
        if let TimeValue::Beats(b) = step.hold {
            let len = beats_to_fixed(b).max(1);
            let late = ctx.beat_at(ctx.now_us).saturating_sub(cur.step_start_beat);
            // Whole steps gone by: normally one. More when the step was
            // shortened while running (or is shorter than a tick): they
            // are skipped, staying on the grid.
            let gone = (late / len).max(1).saturating_mul(len);
            cur.step_start_beat = cur.step_start_beat.saturating_add(gone);
        }
        cur.step_start_us = ctx.now_us;
    } else {
        let hold = step.hold.to_micros(ctx.music.bpm()).max(1);
        cur.step_start_us = cur.step_start_us.saturating_add(hold);
        if ctx.now_us.saturating_sub(cur.step_start_us) > hold {
            cur.step_start_us = ctx.now_us;
        }
        // The next step may count in beats: from the same boundary, on
        // the beat grid.
        let hold = next
            .and_then(|nx| chaser.steps.get(nx))
            .map_or(TimeValue::ZERO, |s| s.hold);
        cur.step_start_beat = beat_origin(hold, ctx.beat_at(cur.step_start_us));
    }
    match next {
        Some(nx) => {
            cur.step = nx;
            Move::To(nx)
        }
        None => Move::End,
    }
}

pub fn valid(ch: u32) -> bool {
    ch != NO_CHANNEL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lerp_ends_exact() {
        assert_eq!(lerp_u16(10, 200, 0, 100), 10);
        assert_eq!(lerp_u16(10, 200, 100, 100), 200);
        assert_eq!(lerp_u16(200, 10, 50, 100), 105);
        assert_eq!(lerp_u16(0, 65535, 5, 0), 65535);
    }

    #[test]
    fn scale_bounds() {
        assert_eq!(scale(65535, 65535), 65535);
        assert_eq!(scale(65535, 0), 0);
        assert_eq!(scale(0, 65535), 0);
    }
}
