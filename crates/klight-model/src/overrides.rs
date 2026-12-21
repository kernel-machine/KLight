//! Live overrides of a movement or matrix effect, set from an animation
//! widget (SPEC §7.6, *Animation widget*). Runtime state: not saved, not
//! undoable; the saved effect never changes.

use serde::{Deserialize, Serialize};

use crate::attributes::Color;
use crate::function::{
    FunctionKind, MatrixAlgorithm, MatrixControls, MatrixEffect, MovementEffect, MovementShape,
};
use crate::ids::FunctionId;

/// One control of an animation widget and its value.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "field", content = "value", rename_all = "snake_case")]
pub enum EffectOverride {
    /// Scale of the width and height of a movement, 0..2.
    Size(f32),
    /// Width of a fan, 0..2.
    Opening(f32),
    /// Center of a movement (SPEC §7.6, *Movement patterns and frame*): pan
    /// and tilt in the units of the movement, degrees or -1..1 on an area.
    CenterPan(f32),
    CenterTilt(f32),
    /// Width and height of a movement, in its units; `Size` scales them.
    Width(f32),
    Height(f32),
    /// The first color of a matrix pattern (color, from).
    Color1(Color),
    /// The second one (background, to).
    Color2(Color),
    /// Width of a chase band, 1..16.
    ChaseWidth(u8),
    /// Spread of a rainbow, 0.25..4.
    Spread(f32),
    /// Scale of the output of a matrix, 0..1.
    Level(f32),
}

/// Ranges of the frame of a movement in degrees (the movement editor's
/// sliders) and on an area.
const DEGREES: FrameRange = FrameRange {
    pan: 270.0,
    tilt: 135.0,
    width: 540.0,
    height: 270.0,
};
const ON_AREA: FrameRange = FrameRange {
    pan: 1.0,
    tilt: 1.0,
    width: 2.0,
    height: 2.0,
};

struct FrameRange {
    pan: f32,
    tilt: f32,
    width: f32,
    height: f32,
}

fn finite(v: f32, lo: f32, hi: f32) -> Option<f32> {
    v.is_finite().then(|| v.clamp(lo, hi))
}

fn finite_color(c: Color) -> Option<Color> {
    (c.r.is_finite() && c.g.is_finite() && c.b.is_finite()).then(|| c.clamped())
}

impl EffectOverride {
    /// Clamped to its range; `None` for a value that is not a number.
    pub fn clamped(self) -> Option<Self> {
        Some(match self {
            EffectOverride::Size(v) => EffectOverride::Size(finite(v, 0.0, 2.0)?),
            EffectOverride::Opening(v) => EffectOverride::Opening(finite(v, 0.0, 2.0)?),
            EffectOverride::CenterPan(v) => {
                EffectOverride::CenterPan(finite(v, -DEGREES.pan, DEGREES.pan)?)
            }
            EffectOverride::CenterTilt(v) => {
                EffectOverride::CenterTilt(finite(v, -DEGREES.tilt, DEGREES.tilt)?)
            }
            EffectOverride::Width(v) => EffectOverride::Width(finite(v, 0.0, DEGREES.width)?),
            EffectOverride::Height(v) => EffectOverride::Height(finite(v, 0.0, DEGREES.height)?),
            EffectOverride::Color1(c) => EffectOverride::Color1(finite_color(c)?),
            EffectOverride::Color2(c) => EffectOverride::Color2(finite_color(c)?),
            EffectOverride::ChaseWidth(w) => EffectOverride::ChaseWidth(w.clamp(1, 16)),
            EffectOverride::Spread(v) => EffectOverride::Spread(finite(v, 0.25, 4.0)?),
            EffectOverride::Level(v) => EffectOverride::Level(finite(v, 0.0, 1.0)?),
        })
    }

    /// The same, held to the range of the effect `kind`: -1..1 and 0..2 for a
    /// movement written on an area, degrees otherwise.
    #[must_use]
    pub fn limited_to(self, kind: &FunctionKind) -> Self {
        let range = match kind {
            FunctionKind::MovementEffect(m) if m.area.is_some() => &ON_AREA,
            _ => return self,
        };
        match self {
            EffectOverride::CenterPan(v) => {
                EffectOverride::CenterPan(v.clamp(-range.pan, range.pan))
            }
            EffectOverride::CenterTilt(v) => {
                EffectOverride::CenterTilt(v.clamp(-range.tilt, range.tilt))
            }
            EffectOverride::Width(v) => EffectOverride::Width(v.clamp(0.0, range.width)),
            EffectOverride::Height(v) => EffectOverride::Height(v.clamp(0.0, range.height)),
            other => other,
        }
    }

    /// Whether the effect has this control (the widget shows only those).
    pub fn applies_to(&self, kind: &FunctionKind) -> bool {
        match kind {
            FunctionKind::MovementEffect(m) => self.applies_to_movement(m),
            FunctionKind::MatrixEffect(m) => self.applies_to_matrix(m),
            _ => false,
        }
    }

    fn applies_to_movement(&self, m: &MovementEffect) -> bool {
        match self {
            EffectOverride::Size(_)
            | EffectOverride::CenterPan(_)
            | EffectOverride::CenterTilt(_)
            | EffectOverride::Width(_)
            | EffectOverride::Height(_) => true,
            EffectOverride::Opening(_) => matches!(m.shape, MovementShape::Fan { .. }),
            _ => false,
        }
    }

    fn applies_to_matrix(&self, m: &MatrixEffect) -> bool {
        let colors = m.controls == MatrixControls::Color;
        match self {
            EffectOverride::Color1(_) => colors && first_color(&m.algorithm).is_some(),
            EffectOverride::Color2(_) => colors && second_color(&m.algorithm).is_some(),
            EffectOverride::ChaseWidth(_) => matches!(m.algorithm, MatrixAlgorithm::Chase { .. }),
            EffectOverride::Spread(_) => matches!(m.algorithm, MatrixAlgorithm::Rainbow { .. }),
            EffectOverride::Level(_) => true,
            EffectOverride::Size(_)
            | EffectOverride::Opening(_)
            | EffectOverride::CenterPan(_)
            | EffectOverride::CenterTilt(_)
            | EffectOverride::Width(_)
            | EffectOverride::Height(_) => false,
        }
    }
}

/// The first color of a pattern, in the order the matrix editor carries
/// them from one algorithm to another (color, from).
pub fn first_color(a: &MatrixAlgorithm) -> Option<Color> {
    match a {
        MatrixAlgorithm::Solid { color }
        | MatrixAlgorithm::Chase { color, .. }
        | MatrixAlgorithm::Stripes { color, .. }
        | MatrixAlgorithm::Wave { color, .. }
        | MatrixAlgorithm::Text { color, .. }
        | MatrixAlgorithm::Fill { color, .. }
        | MatrixAlgorithm::Twinkle { color, .. } => Some(*color),
        MatrixAlgorithm::Gradient { from, .. } => Some(*from),
        MatrixAlgorithm::Rainbow { .. } => None,
    }
}

/// The second one (background, to).
pub fn second_color(a: &MatrixAlgorithm) -> Option<Color> {
    match a {
        MatrixAlgorithm::Chase { background, .. }
        | MatrixAlgorithm::Stripes { background, .. }
        | MatrixAlgorithm::Fill { background, .. }
        | MatrixAlgorithm::Twinkle { background, .. } => Some(*background),
        MatrixAlgorithm::Gradient { to, .. } => Some(*to),
        _ => None,
    }
}

/// The overrides of one effect function; `None` keeps the saved value.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct EffectOverrides {
    pub function: FunctionId,
    #[serde(default)]
    pub size: Option<f32>,
    #[serde(default)]
    pub opening: Option<f32>,
    /// The frame of a movement: center, width and height set from the pad.
    #[serde(default)]
    pub center_pan: Option<f32>,
    #[serde(default)]
    pub center_tilt: Option<f32>,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default)]
    pub color1: Option<Color>,
    #[serde(default)]
    pub color2: Option<Color>,
    #[serde(default)]
    pub chase_width: Option<u8>,
    #[serde(default)]
    pub spread: Option<f32>,
    #[serde(default)]
    pub level: Option<f32>,
}

impl EffectOverrides {
    pub const fn new(function: FunctionId) -> Self {
        Self {
            function,
            size: None,
            opening: None,
            center_pan: None,
            center_tilt: None,
            width: None,
            height: None,
            color1: None,
            color2: None,
            chase_width: None,
            spread: None,
            level: None,
        }
    }

    /// Sets one control, clamped; `false` for a value that is not a number.
    pub fn set(&mut self, o: EffectOverride) -> bool {
        let Some(o) = o.clamped() else {
            return false;
        };
        match o {
            EffectOverride::Size(v) => self.size = Some(v),
            EffectOverride::Opening(v) => self.opening = Some(v),
            EffectOverride::CenterPan(v) => self.center_pan = Some(v),
            EffectOverride::CenterTilt(v) => self.center_tilt = Some(v),
            EffectOverride::Width(v) => self.width = Some(v),
            EffectOverride::Height(v) => self.height = Some(v),
            EffectOverride::Color1(c) => self.color1 = Some(c),
            EffectOverride::Color2(c) => self.color2 = Some(c),
            EffectOverride::ChaseWidth(w) => self.chase_width = Some(w),
            EffectOverride::Spread(v) => self.spread = Some(v),
            EffectOverride::Level(v) => self.level = Some(v),
        }
        true
    }

    /// The movement with the frame and the opening these overrides give it,
    /// as it plays; `None` when they change nothing. Size is not applied: it
    /// scales the shape while it is drawn.
    pub fn framed(&self, e: &MovementEffect) -> Option<MovementEffect> {
        self.framed_with(e, true)
    }

    /// The same without the opening: the frame a pad edits. The width it
    /// drags is written back as the width override, which the opening then
    /// multiplies; drawing the product would apply the opening twice.
    pub fn framed_frame(&self, e: &MovementEffect) -> Option<MovementEffect> {
        self.framed_with(e, false)
    }

    fn framed_with(&self, e: &MovementEffect, with_opening: bool) -> Option<MovementEffect> {
        let opening = self
            .opening
            .filter(|_| with_opening && matches!(e.shape, MovementShape::Fan { .. }));
        if self.center_pan.is_none()
            && self.center_tilt.is_none()
            && self.width.is_none()
            && self.height.is_none()
            && opening.is_none()
        {
            return None;
        }
        let mut e = e.clone();
        e.center_pan = self.center_pan.unwrap_or(e.center_pan);
        e.center_tilt = self.center_tilt.unwrap_or(e.center_tilt);
        e.width = self.width.unwrap_or(e.width) * opening.unwrap_or(1.0);
        e.height = self.height.unwrap_or(e.height);
        Some(e)
    }

    /// The same, clamped again (as read from a client or a file); the
    /// values that are not numbers are dropped.
    pub fn clamped(self) -> Self {
        let mut out = Self::new(self.function);
        let all = [
            self.size.map(EffectOverride::Size),
            self.opening.map(EffectOverride::Opening),
            self.center_pan.map(EffectOverride::CenterPan),
            self.center_tilt.map(EffectOverride::CenterTilt),
            self.width.map(EffectOverride::Width),
            self.height.map(EffectOverride::Height),
            self.color1.map(EffectOverride::Color1),
            self.color2.map(EffectOverride::Color2),
            self.chase_width.map(EffectOverride::ChaseWidth),
            self.spread.map(EffectOverride::Spread),
            self.level.map(EffectOverride::Level),
        ];
        for o in all.into_iter().flatten() {
            out.set(o);
        }
        out
    }

    /// The same without the controls the effect `kind` does not have (it was
    /// edited since they were set): they would still change its output, with
    /// no control on the widget to put them back.
    pub fn applicable_to(self, kind: &FunctionKind) -> Self {
        let mut out = Self::new(self.function);
        let all = [
            self.size.map(EffectOverride::Size),
            self.opening.map(EffectOverride::Opening),
            self.center_pan.map(EffectOverride::CenterPan),
            self.center_tilt.map(EffectOverride::CenterTilt),
            self.width.map(EffectOverride::Width),
            self.height.map(EffectOverride::Height),
            self.color1.map(EffectOverride::Color1),
            self.color2.map(EffectOverride::Color2),
            self.chase_width.map(EffectOverride::ChaseWidth),
            self.spread.map(EffectOverride::Spread),
            self.level.map(EffectOverride::Level),
        ];
        for o in all.into_iter().flatten() {
            if o.applies_to(kind) {
                out.set(o.limited_to(kind));
            }
        }
        out
    }
}

/// A control of an animation widget a MIDI control can be mapped to
/// (SPEC §7.6, *Animation widget*). Colors are set with palette buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum AnimationControl {
    /// Starts the effect, or stops it (a button).
    StartStop,
    /// Back to the saved effect (a button).
    Reset,
    Speed,
    Size,
    Opening,
    ChaseWidth,
    Spread,
    Level,
}

impl AnimationControl {
    pub const ALL: [AnimationControl; 8] = [
        AnimationControl::StartStop,
        AnimationControl::Reset,
        AnimationControl::Speed,
        AnimationControl::Size,
        AnimationControl::Opening,
        AnimationControl::ChaseWidth,
        AnimationControl::Spread,
        AnimationControl::Level,
    ];

    /// Its name on the widget.
    pub fn label(self) -> &'static str {
        match self {
            AnimationControl::StartStop => "Start/Stop",
            AnimationControl::Reset => "Reset",
            AnimationControl::Speed => "Speed",
            AnimationControl::Size => "Size",
            AnimationControl::Opening => "Opening",
            AnimationControl::ChaseWidth => "Chase width",
            AnimationControl::Spread => "Spread",
            AnimationControl::Level => "Level",
        }
    }

    /// Whether the effect has it (the widget shows only those).
    pub fn applies_to(self, kind: &FunctionKind) -> bool {
        match self {
            AnimationControl::StartStop | AnimationControl::Reset | AnimationControl::Speed => {
                matches!(
                    kind,
                    FunctionKind::MovementEffect(_) | FunctionKind::MatrixEffect(_)
                )
            }
            c => c.override_at(1.0).is_some_and(|o| o.applies_to(kind)),
        }
    }

    /// Whether a fader or knob drives it (with soft takeover), not a button.
    pub fn is_level(self) -> bool {
        !matches!(self, AnimationControl::StartStop | AnimationControl::Reset)
    }

    /// The override a control at `v` (0..1) sets; `None` for the buttons
    /// and for speed, which is not an override.
    pub fn override_at(self, v: f32) -> Option<EffectOverride> {
        let v = if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        };
        Some(match self {
            AnimationControl::Size => EffectOverride::Size(2.0 * v),
            AnimationControl::Opening => EffectOverride::Opening(2.0 * v),
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            AnimationControl::ChaseWidth => {
                EffectOverride::ChaseWidth(1 + (15.0 * v).round() as u8)
            }
            // Log scale: 1 in the middle.
            AnimationControl::Spread => EffectOverride::Spread(0.25 * 16f32.powf(v)),
            AnimationControl::Level => EffectOverride::Level(v),
            AnimationControl::StartStop | AnimationControl::Reset | AnimationControl::Speed => {
                return None
            }
        })
    }

    /// Where a control sits for the effect as it plays now (the inverse of
    /// [`override_at`](Self::override_at)), for soft takeover.
    pub fn position(self, kind: &FunctionKind, o: Option<&EffectOverrides>) -> f32 {
        let saved = |m: &MatrixEffect| match m.algorithm {
            MatrixAlgorithm::Chase { width, .. } => (f32::from(width), 1.0),
            MatrixAlgorithm::Rainbow { spread } => (1.0, spread),
            _ => (1.0, 1.0),
        };
        let (width, spread) = match kind {
            FunctionKind::MatrixEffect(m) => saved(m),
            _ => (1.0, 1.0),
        };
        let pos = match self {
            AnimationControl::Size => o.and_then(|o| o.size).unwrap_or(1.0) / 2.0,
            AnimationControl::Opening => o.and_then(|o| o.opening).unwrap_or(1.0) / 2.0,
            AnimationControl::ChaseWidth => {
                (o.and_then(|o| o.chase_width).map_or(width, f32::from) - 1.0) / 15.0
            }
            AnimationControl::Spread => {
                (o.and_then(|o| o.spread).unwrap_or(spread) / 0.25).log(16.0)
            }
            AnimationControl::Level => o.and_then(|o| o.level).unwrap_or(1.0),
            AnimationControl::StartStop | AnimationControl::Reset | AnimationControl::Speed => 0.0,
        };
        if pos.is_finite() {
            pos.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_control_sits_where_its_override_puts_it() {
        let kind = FunctionKind::MatrixEffect(MatrixEffect {
            group: crate::ids::GroupId(1),
            algorithm: MatrixAlgorithm::Chase {
                color: Color::RED,
                background: Color::BLACK,
                width: 4,
                tail: 0,
            },
            step: crate::TimeValue::Ms(1000),
            direction: crate::function::Direction::Forward,
            axis: crate::MatrixAxis::Horizontal,
            controls: MatrixControls::Color,
            run_mode: crate::function::RunMode::Loop,
            fade_in: crate::TimeValue::ZERO,
            fade_out: crate::TimeValue::ZERO,
        });
        use AnimationControl as C;
        assert!((C::ChaseWidth.position(&kind, None) - 0.2).abs() < 1e-6);
        assert!((C::Level.position(&kind, None) - 1.0).abs() < 1e-6);
        assert!((C::Spread.position(&kind, None) - 0.5).abs() < 1e-6);
        assert_eq!(
            C::Spread.override_at(0.5),
            Some(EffectOverride::Spread(1.0))
        );
        for c in [C::Size, C::Opening, C::ChaseWidth, C::Spread, C::Level] {
            for v in [0.0, 0.2, 0.6, 1.0] {
                let mut o = EffectOverrides::new(FunctionId(1));
                assert!(o.set(c.override_at(v).unwrap()));
                assert!((c.position(&kind, Some(&o)) - v).abs() < 1e-5, "{c:?} {v}");
            }
        }
        assert_eq!(C::Reset.override_at(0.5), None);
        assert!(!C::Reset.is_level() && C::Size.is_level());
    }

    #[test]
    fn values_are_clamped_and_nan_refused() {
        let mut o = EffectOverrides::new(FunctionId(1));
        assert!(o.set(EffectOverride::Size(5.0)));
        assert!(o.set(EffectOverride::Opening(-1.0)));
        assert!(o.set(EffectOverride::ChaseWidth(40)));
        assert!(o.set(EffectOverride::Spread(0.0)));
        assert!(o.set(EffectOverride::Level(1.5)));
        assert!(o.set(EffectOverride::Color1(Color::new(2.0, -1.0, 0.5))));
        assert!(!o.set(EffectOverride::Size(f32::NAN)));
        assert!(!o.set(EffectOverride::Color2(Color::new(f32::INFINITY, 0.0, 0.0))));
        assert_eq!(o.size, Some(2.0));
        assert_eq!(o.opening, Some(0.0));
        assert_eq!(o.chase_width, Some(16));
        assert_eq!(o.spread, Some(0.25));
        assert_eq!(o.level, Some(1.0));
        assert_eq!(o.color1, Some(Color::new(1.0, 0.0, 0.5)));
        assert_eq!(o.color2, None);
        assert!(o.set(EffectOverride::ChaseWidth(0)));
        assert_eq!(o.chase_width, Some(1));
    }

    #[test]
    fn clamped_drops_what_is_not_a_number() {
        let mut o = EffectOverrides::new(FunctionId(1));
        o.size = Some(f32::NAN);
        o.level = Some(3.0);
        let o = o.clamped();
        assert_eq!(o.size, None);
        assert_eq!(o.level, Some(1.0));
    }
}
