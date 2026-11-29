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
            EffectOverride::Color1(c) => EffectOverride::Color1(finite_color(c)?),
            EffectOverride::Color2(c) => EffectOverride::Color2(finite_color(c)?),
            EffectOverride::ChaseWidth(w) => EffectOverride::ChaseWidth(w.clamp(1, 16)),
            EffectOverride::Spread(v) => EffectOverride::Spread(finite(v, 0.25, 4.0)?),
            EffectOverride::Level(v) => EffectOverride::Level(finite(v, 0.0, 1.0)?),
        })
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
            EffectOverride::Size(_) => true,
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
            EffectOverride::Size(_) | EffectOverride::Opening(_) => false,
        }
    }
}

/// The first color of a pattern, in the order the matrix editor carries
/// them from one algorithm to another (color, from).
pub fn first_color(a: &MatrixAlgorithm) -> Option<Color> {
    match a {
        MatrixAlgorithm::Solid { color }
        | MatrixAlgorithm::Chase { color, .. }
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
            EffectOverride::Color1(c) => self.color1 = Some(c),
            EffectOverride::Color2(c) => self.color2 = Some(c),
            EffectOverride::ChaseWidth(w) => self.chase_width = Some(w),
            EffectOverride::Spread(v) => self.spread = Some(v),
            EffectOverride::Level(v) => self.level = Some(v),
        }
        true
    }

    /// The same, clamped again (as read from a client or a file); the
    /// values that are not numbers are dropped.
    pub fn clamped(self) -> Self {
        let mut out = Self::new(self.function);
        let all = [
            self.size.map(EffectOverride::Size),
            self.opening.map(EffectOverride::Opening),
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
