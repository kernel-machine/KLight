//! Runtime state: what is playing right now. Published by the engine as
//! immutable snapshots and saved frequently so the supervisor can restore
//! it after a restart.

use serde::{Deserialize, Serialize};

use crate::attributes::AttributeValue;
use crate::command::OperatingMode;
use crate::function::Target;
use crate::ids::{AreaId, FunctionId, UniverseId, WidgetId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum TempoSource {
    #[default]
    Internal,
    Tap,
    MidiClock,
    /// An Ableton Link session.
    #[serde(alias = "External")]
    Link,
    /// The beats of DJ software, through OS2L.
    Os2l,
}

impl TempoSource {
    /// Whether the tempo comes from reports that can stop arriving.
    pub fn is_external(self) -> bool {
        matches!(
            self,
            TempoSource::MidiClock | TempoSource::Link | TempoSource::Os2l
        )
    }
}

/// The tempo source the operator chose (SPEC §8.4). Only it drives the clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum SyncSource {
    /// Taps and BPM set by hand.
    #[default]
    Tap,
    MidiClock,
    Link,
    Os2l,
}

impl SyncSource {
    /// What drives the clock while this source is followed; `None` for Tap,
    /// which has no reports to follow.
    pub fn external(self) -> Option<TempoSource> {
        match self {
            SyncSource::Tap => None,
            SyncSource::MidiClock => Some(TempoSource::MidiClock),
            SyncSource::Link => Some(TempoSource::Link),
            SyncSource::Os2l => Some(TempoSource::Os2l),
        }
    }
}

/// What the chosen source is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum SyncState {
    /// Tap is chosen.
    #[default]
    Off,
    /// No report of the source has driven the clock yet.
    Waiting,
    Following,
    /// The source went silent: running at the last known BPM.
    Lost,
    /// The operator took the tempo over until they resume.
    Suspended,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TempoStatus {
    pub bpm: f64,
    pub source: TempoSource,
    /// The active source was lost: running at the last known BPM.
    pub freewheel: bool,
    pub beats_per_bar: u8,
    /// The source the operator chose.
    #[serde(default)]
    pub sync: SyncSource,
    /// A tap or a BPM set by hand suspended the chosen source.
    #[serde(default)]
    pub held: bool,
}

impl TempoStatus {
    pub fn sync_state(&self) -> SyncState {
        let Some(external) = self.sync.external() else {
            return SyncState::Off;
        };
        if self.held {
            SyncState::Suspended
        } else if self.source != external {
            SyncState::Waiting
        } else if self.freewheel {
            SyncState::Lost
        } else {
            SyncState::Following
        }
    }

    /// Back to Tap at the same tempo: how the software starts.
    pub fn reset_sync(&mut self) {
        self.sync = SyncSource::Tap;
        self.held = false;
        if self.source.is_external() {
            self.source = TempoSource::Internal;
        }
        self.freewheel = false;
    }
}

/// Longest a tempo lamp stays lit on each beat.
pub const BEAT_FLASH_MAX_MS: f64 = 120.0;

/// A lamp that blinks on the beat (tap buttons, tempo LEDs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BeatFlash {
    pub on: bool,
    /// The beat starts a bar (accent).
    pub down: bool,
}

/// Lamp state at musical position `beat` (in beats) for the given tempo: lit
/// at the start of every beat for a third of the beat, at most
/// [`BEAT_FLASH_MAX_MS`]. Invalid input (NaN, no tempo) keeps the lamp off.
pub fn beat_flash(beat: f64, bpm: f64, beats_per_bar: u8) -> BeatFlash {
    if !(bpm.is_finite() && bpm > 0.0 && beat.is_finite()) {
        return BeatFlash::default();
    }
    let beat_ms = 60_000.0 / bpm;
    let whole = beat.floor();
    let into_ms = (beat - whole) * beat_ms;
    let bar = f64::from(beats_per_bar.max(1));
    BeatFlash {
        on: into_ms < BEAT_FLASH_MAX_MS.min(beat_ms * 0.3),
        down: whole.rem_euclid(bar) == 0.0,
    }
}

fn speed_one() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ActiveFunction {
    pub id: FunctionId,
    pub level: f32,
    /// Current cue (cue lists) or step (chasers).
    #[serde(default)]
    pub position: Option<u32>,
    #[serde(default)]
    pub paused: bool,
    /// Speed factor (SPEC §7.6, *Function speed*); 1 when absent.
    #[serde(default = "speed_one")]
    pub speed: f32,
    /// Functions played inside this one: the current step of a chaser and the
    /// members of a collection (itself running, or as that step).
    #[serde(default)]
    pub playing: Vec<FunctionId>,
    /// Where a shuffled chaser is in its random order, so that a restored
    /// state or the sandbox plays on with the same steps.
    #[serde(default)]
    pub shuffle: Option<ShufflePosition>,
    /// A change by hand is armed, waiting for its beat (not restored).
    #[serde(default)]
    pub pending: bool,
}

/// The random order of a shuffled chaser (SPEC §7.5): the order of a pass is
/// a function of `seed` and `pass`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ShufflePosition {
    pub seed: u32,
    pub pass: u32,
    /// Place in the order of this pass.
    pub at: u32,
    /// Last step of the pass before, which this one does not start with.
    #[serde(default)]
    pub after: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProgrammerEntry {
    pub target: Target,
    pub value: AttributeValue,
}

/// A DMX channel set directly (overrides the patch), by the Simple Desk or by
/// a channel fader of the console.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ChannelOverride {
    pub universe: UniverseId,
    /// 1-based DMX address.
    pub address: u16,
    pub value: u8,
    /// The channel fader holding it (`None`: the Simple Desk).
    #[serde(default)]
    pub widget: Option<WidgetId>,
    /// It is fading back to the layers below.
    #[serde(default)]
    pub releasing: bool,
}

/// A channel fader of the console.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ChannelFader {
    pub widget: WidgetId,
    /// Where it was last moved to, 0..=1 (a position pad: its pan).
    pub level: f32,
    /// A position pad: where its tilt was last moved to, 0..=1 (0 for a
    /// fader).
    #[serde(default)]
    pub tilt: f32,
    /// It holds its channels (and is lit).
    pub taken: bool,
    /// Counts the times it lost its channels, so that a controller that was
    /// driving it knows it has to catch up again.
    #[serde(default)]
    pub releases: u32,
}

/// Narrowest focus: a twentieth of the area.
pub const MIN_FOCUS_ZOOM: f32 = 0.05;

/// The live focus of an area: a sub-rectangle of it, in the units of the
/// area (-1..1 on each axis, 1 the whole area). `x`, `y` and `zoom` are where
/// the focus is now, and the `target_*` where it is going (they differ while
/// a glide runs).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AreaFocus {
    pub area: AreaId,
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
    pub target_x: f32,
    pub target_y: f32,
    pub target_zoom: f32,
}

impl AreaFocus {
    /// The whole area, standing still.
    pub fn whole(area: AreaId) -> Self {
        Self {
            area,
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
            target_x: 0.0,
            target_y: 0.0,
            target_zoom: 1.0,
        }
    }
}

/// A focus kept inside its area: the zoom between [`MIN_FOCUS_ZOOM`] and 1,
/// and the center so that the rectangle does not leave the area.
pub fn clamp_focus(x: f32, y: f32, zoom: f32) -> (f32, f32, f32) {
    let zoom = zoom.clamp(MIN_FOCUS_ZOOM, 1.0);
    let room = 1.0 - zoom;
    (x.clamp(-room, room), y.clamp(-room, room), zoom)
}

/// Focus center for a pad position (`x` left to right and `y` bottom to top,
/// 0..=1): the pad covers every center the rectangle can have at `zoom`.
pub fn focus_from_pad(x: f32, y: f32, zoom: f32) -> (f32, f32) {
    let room = 1.0 - zoom.clamp(MIN_FOCUS_ZOOM, 1.0);
    (
        (x.clamp(0.0, 1.0) * 2.0 - 1.0) * room,
        (y.clamp(0.0, 1.0) * 2.0 - 1.0) * room,
    )
}

/// Pad position (0..=1, bottom to top) of a focus: the inverse of
/// [`focus_from_pad`]; the middle when the whole area is shown.
pub fn pad_from_focus(x: f32, y: f32, zoom: f32) -> (f32, f32) {
    let room = 1.0 - zoom.clamp(MIN_FOCUS_ZOOM, 1.0);
    if room <= f32::EPSILON {
        return (0.5, 0.5);
    }
    (((x / room) + 1.0) / 2.0, ((y / room) + 1.0) / 2.0)
}

/// Zoom of a knob position (0 shows the whole area, 1 the smallest focus).
pub fn zoom_from_knob(v: f32) -> f32 {
    1.0 - v.clamp(0.0, 1.0) * (1.0 - MIN_FOCUS_ZOOM)
}

/// Knob position of a zoom: the inverse of [`zoom_from_knob`].
pub fn knob_from_zoom(zoom: f32) -> f32 {
    (1.0 - zoom.clamp(MIN_FOCUS_ZOOM, 1.0)) / (1.0 - MIN_FOCUS_ZOOM)
}

/// Persistable runtime state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RuntimeState {
    pub mode: OperatingMode,
    pub grand_master: f32,
    pub blackout: bool,
    pub active: Vec<ActiveFunction>,
    pub programmer: Vec<ProgrammerEntry>,
    pub tempo: TempoStatus,
    /// Raw channel values from the Simple Desk.
    #[serde(default)]
    pub channels: Vec<ChannelOverride>,
    /// The focus of every area of the show.
    #[serde(default)]
    pub area_focus: Vec<AreaFocus>,
    /// The current page of every frame of the console.
    #[serde(default)]
    pub frame_pages: Vec<crate::vc::FramePage>,
    /// Every channel fader of the console.
    #[serde(default)]
    pub faders: Vec<ChannelFader>,
    /// The palette buttons applied, in the order they were pressed (the last
    /// one wins).
    #[serde(default)]
    pub palettes: Vec<crate::ids::WidgetId>,
    /// What the animation widgets changed in the effects, by function
    /// (SPEC §7.6, *Animation widget*).
    #[serde(default)]
    pub effect_overrides: Vec<crate::overrides::EffectOverrides>,
    /// The pattern each animation widget acts on: the one pressed last
    /// (SPEC §7.6, *Movement patterns and frame*). A widget not listed is on
    /// its first pattern.
    #[serde(default)]
    pub pattern_selection: Vec<PatternSelection>,
}

/// The pattern of an animation widget that its controls act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PatternSelection {
    pub widget: crate::ids::WidgetId,
    pub function: crate::ids::FunctionId,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            mode: OperatingMode::Design,
            grand_master: 1.0,
            blackout: false,
            active: Vec::new(),
            programmer: Vec::new(),
            tempo: TempoStatus {
                bpm: 120.0,
                source: TempoSource::Internal,
                freewheel: false,
                beats_per_bar: 4,
                sync: SyncSource::Tap,
                held: false,
            },
            channels: Vec::new(),
            area_focus: Vec::new(),
            frame_pages: Vec::new(),
            faders: Vec::new(),
            palettes: Vec::new(),
            effect_overrides: Vec::new(),
            pattern_selection: Vec::new(),
        }
    }
}

/// Snapshot published to clients (runtime state plus diagnostics).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RuntimeSnapshot {
    /// Increases on every published change.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub seq: u64,
    pub state: RuntimeState,
    pub undo_depth: u32,
    pub redo_depth: u32,
    /// Problems found while compiling the show (unresolved references,
    /// ignored attributes, conflicts).
    pub warnings: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beat_flash_lights_the_start_of_each_beat() {
        // 120 BPM: a beat every 500 ms, lit for 120 ms.
        let f = |beat| beat_flash(beat, 120.0, 4);
        assert_eq!(
            f(8.0),
            BeatFlash {
                on: true,
                down: true
            }
        );
        assert!(f(8.2).on); // 100 ms in
        assert!(!f(8.3).on); // 150 ms in
        assert_eq!(
            f(9.0),
            BeatFlash {
                on: true,
                down: false
            }
        );
        assert_eq!(
            f(12.0),
            BeatFlash {
                on: true,
                down: true
            }
        );
    }

    #[test]
    fn beat_flash_is_shorter_at_fast_tempos_and_safe_on_bad_input() {
        // 300 BPM: 200 ms beat, lit for 30% = 60 ms.
        assert!(beat_flash(1.25, 300.0, 4).on); // 50 ms in
        assert!(!beat_flash(1.35, 300.0, 4).on); // 70 ms in
        assert!(!beat_flash(1.0, 0.0, 4).on);
        assert!(!beat_flash(f64::NAN, 120.0, 4).on);
        assert!(!beat_flash(1.0, f64::INFINITY, 4).on);
        // Negative positions are fine too (bar counted backwards).
        assert!(beat_flash(-4.0, 120.0, 4).down);
    }
}
