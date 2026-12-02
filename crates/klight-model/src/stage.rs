//! The stage layout (SPEC §7.8): a plan of the venue seen from above, used
//! only to draw the output. Nothing here changes what is sent to the lights.
//!
//! The plan is `width_m` wide and `depth_m` deep. `x_m` grows to the right and
//! `y_m` towards the audience, both as seen from above with the audience at
//! the bottom. A fixture can be placed outside the plan (a truss over the
//! audience).

use serde::{Deserialize, Serialize};

use crate::ids::FixtureId;

/// Default size of a new plan, in metres.
pub const DEFAULT_STAGE_WIDTH: f32 = 12.0;
pub const DEFAULT_STAGE_DEPTH: f32 = 8.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct StageLayout {
    pub width_m: f32,
    pub depth_m: f32,
    /// At most one per fixture, only for patched fixtures.
    pub fixtures: Vec<StagePlacement>,
}

impl Default for StageLayout {
    fn default() -> Self {
        Self {
            width_m: DEFAULT_STAGE_WIDTH,
            depth_m: DEFAULT_STAGE_DEPTH,
            fixtures: Vec::new(),
        }
    }
}

/// How a fixture is mounted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Mount {
    /// On a truss or a bar, pointing down.
    #[default]
    Hung,
    /// On the floor or a stand, pointing up.
    Standing,
}

/// Where one patched fixture is on the plan.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StagePlacement {
    pub fixture: FixtureId,
    pub x_m: f32,
    pub y_m: f32,
    /// Mounting height above the floor.
    pub height_m: f32,
    /// The direction a positive tilt leans the beam to at pan 0, on the plan,
    /// in degrees clockwise from "towards the audience" (down on the plan).
    pub rotation_deg: f32,
    #[serde(default)]
    pub mount: Mount,
    /// Tilt of the fixture about its right-hand axis, in degrees, applied
    /// after `rotation_deg` and relative to `mount` (a head hung on the side
    /// of a truss is `Hung` with 90°). Euler order: yaw (`rotation_deg`),
    /// then pitch, then roll, each about the axis the previous one left.
    #[serde(default)]
    pub pitch_deg: f32,
    /// Turn of the fixture about its forward axis, in degrees, after the pitch.
    #[serde(default)]
    pub roll_deg: f32,
}

/// Why a stage layout or a placement is refused.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum StageError {
    #[error("the stage size must be finite and greater than zero")]
    BadSize,
    #[error("fixture {0}: the position, height and angles must be finite numbers")]
    NotFinite(u32),
    #[error("fixture {0} is placed twice")]
    Duplicate(u32),
    #[error("fixture {0} is not patched")]
    NotPatched(u32),
}

/// Checks a size of the plan.
pub fn check_size(width_m: f32, depth_m: f32) -> Result<(), StageError> {
    if width_m.is_finite() && depth_m.is_finite() && width_m > 0.0 && depth_m > 0.0 {
        Ok(())
    } else {
        Err(StageError::BadSize)
    }
}

impl StagePlacement {
    pub fn check(&self) -> Result<(), StageError> {
        if [
            self.x_m,
            self.y_m,
            self.height_m,
            self.rotation_deg,
            self.pitch_deg,
            self.roll_deg,
        ]
        .iter()
        .all(|v| v.is_finite())
        {
            Ok(())
        } else {
            Err(StageError::NotFinite(self.fixture.0))
        }
    }
}

impl StageLayout {
    pub fn placement(&self, fixture: FixtureId) -> Option<&StagePlacement> {
        self.fixtures.iter().find(|p| p.fixture == fixture)
    }

    /// Adds or replaces the placements, all or none: each must be finite,
    /// for a patched fixture (`is_patched`), and named once in `placements`.
    pub fn place(
        &mut self,
        placements: &[StagePlacement],
        is_patched: impl Fn(FixtureId) -> bool,
    ) -> Result<(), StageError> {
        for (i, p) in placements.iter().enumerate() {
            p.check()?;
            if !is_patched(p.fixture) {
                return Err(StageError::NotPatched(p.fixture.0));
            }
            if placements
                .iter()
                .take(i)
                .any(|other| other.fixture == p.fixture)
            {
                return Err(StageError::Duplicate(p.fixture.0));
            }
        }
        for p in placements {
            match self.fixtures.iter_mut().find(|e| e.fixture == p.fixture) {
                Some(existing) => *existing = *p,
                None => self.fixtures.push(*p),
            }
        }
        Ok(())
    }

    /// Removes the placements of `fixtures` (those not placed are ignored).
    pub fn unplace(&mut self, fixtures: &[FixtureId]) {
        self.fixtures.retain(|p| !fixtures.contains(&p.fixture));
    }

    /// Makes a loaded layout valid: a bad size becomes the default, and
    /// placements that are not finite, for fixtures that are not patched, or
    /// for a fixture already placed, are dropped. Says what it changed.
    pub fn sanitize(&mut self, is_patched: impl Fn(FixtureId) -> bool) -> Vec<String> {
        let mut warnings = Vec::new();
        if check_size(self.width_m, self.depth_m).is_err() {
            warnings.push(format!(
                "stage size {} × {} m is not valid: reset to {} × {} m",
                self.width_m, self.depth_m, DEFAULT_STAGE_WIDTH, DEFAULT_STAGE_DEPTH
            ));
            self.width_m = DEFAULT_STAGE_WIDTH;
            self.depth_m = DEFAULT_STAGE_DEPTH;
        }
        let mut kept: Vec<StagePlacement> = Vec::with_capacity(self.fixtures.len());
        for p in &self.fixtures {
            let problem = if let Err(e) = p.check() {
                Some(e)
            } else if !is_patched(p.fixture) {
                Some(StageError::NotPatched(p.fixture.0))
            } else if kept.iter().any(|k| k.fixture == p.fixture) {
                Some(StageError::Duplicate(p.fixture.0))
            } else {
                None
            };
            match problem {
                Some(e) => warnings.push(format!("stage placement dropped: {e}")),
                None => kept.push(*p),
            }
        }
        self.fixtures = kept;
        warnings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(id: u32, x: f32) -> StagePlacement {
        StagePlacement {
            fixture: FixtureId(id),
            x_m: x,
            y_m: 1.0,
            height_m: 4.0,
            rotation_deg: 0.0,
            mount: Mount::Hung,
            pitch_deg: 0.0,
            roll_deg: 0.0,
        }
    }

    #[test]
    fn a_layout_without_a_size_takes_the_default_one() {
        let s: StageLayout = serde_json::from_str(r#"{"fixtures": []}"#).unwrap();
        assert_eq!(s, StageLayout::default());
    }

    #[test]
    fn size_must_be_finite_and_positive() {
        assert!(check_size(12.0, 8.0).is_ok());
        assert_eq!(check_size(0.0, 8.0), Err(StageError::BadSize));
        assert_eq!(check_size(12.0, -1.0), Err(StageError::BadSize));
        assert_eq!(check_size(f32::NAN, 8.0), Err(StageError::BadSize));
        assert_eq!(check_size(12.0, f32::INFINITY), Err(StageError::BadSize));
    }

    #[test]
    fn place_adds_and_replaces() {
        let mut s = StageLayout::default();
        s.place(&[at(1, 1.0), at(2, 2.0)], |_| true).unwrap();
        s.place(&[at(1, 5.0)], |_| true).unwrap();
        assert_eq!(s.fixtures, vec![at(1, 5.0), at(2, 2.0)]);
    }

    #[test]
    fn place_is_all_or_none() {
        let mut s = StageLayout::default();
        let bad = StagePlacement {
            height_m: f32::NAN,
            ..at(2, 0.0)
        };
        assert_eq!(
            s.place(&[at(1, 1.0), bad], |_| true),
            Err(StageError::NotFinite(2))
        );
        assert_eq!(
            s.place(&[at(1, 1.0), at(3, 0.0)], |f| f.0 != 3),
            Err(StageError::NotPatched(3))
        );
        assert_eq!(
            s.place(&[at(1, 1.0), at(1, 2.0)], |_| true),
            Err(StageError::Duplicate(1))
        );
        assert!(s.fixtures.is_empty());
    }

    #[test]
    fn unplace_ignores_fixtures_not_placed() {
        let mut s = StageLayout::default();
        s.place(&[at(1, 1.0), at(2, 2.0)], |_| true).unwrap();
        s.unplace(&[FixtureId(2), FixtureId(9)]);
        assert_eq!(s.fixtures, vec![at(1, 1.0)]);
    }

    #[test]
    fn sanitize_drops_what_is_not_valid_and_says_so() {
        let mut s = StageLayout {
            width_m: 0.0,
            depth_m: 8.0,
            fixtures: vec![at(1, 1.0), at(1, 2.0), at(2, f32::INFINITY), at(3, 3.0)],
        };
        let warnings = s.sanitize(|f| f.0 != 3);
        assert_eq!(s.width_m, DEFAULT_STAGE_WIDTH);
        assert_eq!(s.fixtures, vec![at(1, 1.0)]);
        assert_eq!(warnings.len(), 4);
    }

    #[test]
    fn a_show_file_without_mount_reads_as_hung() {
        let p: StagePlacement =
            serde_json::from_str(r#"{"fixture":1,"x_m":1,"y_m":2,"height_m":3,"rotation_deg":0}"#)
                .unwrap();
        assert_eq!(p.mount, Mount::Hung);
    }

    #[test]
    fn a_show_file_without_pitch_and_roll_reads_them_as_zero() {
        let p: StagePlacement =
            serde_json::from_str(r#"{"fixture":1,"x_m":1,"y_m":2,"height_m":3,"rotation_deg":0}"#)
                .unwrap();
        assert_eq!((p.pitch_deg, p.roll_deg), (0.0, 0.0));
    }

    #[test]
    fn pitch_and_roll_must_be_finite() {
        let bad = StagePlacement {
            pitch_deg: f32::NAN,
            ..at(1, 0.0)
        };
        assert_eq!(bad.check(), Err(StageError::NotFinite(1)));
        let bad = StagePlacement {
            roll_deg: f32::INFINITY,
            ..at(1, 0.0)
        };
        assert_eq!(bad.check(), Err(StageError::NotFinite(1)));
    }
}
