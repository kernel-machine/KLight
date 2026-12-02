//! The beam of a moving head (SPEC §7.8).
//!
//! The beam is first computed in space, as the light leaves the head: where
//! it starts, where it points and how wide it opens. That is the physics,
//! the same for every view. A view then projects it: [`Beam::on_plan`] is
//! the top view of the stage panel; a 3D view would use the beam as it is.
//! How long a beam is drawn, or how small a pool can get before it is not
//! seen, are choices of the view and are not made here.
//!
//! Axes, in metres: `x` grows to the right of the plan, `y` towards the
//! audience, `z` up from the floor. On the plan a direction of 0° points at
//! the audience and angles grow clockwise seen from above.

use klight_model::{Mount, StagePlacement};

use crate::decode::HeadLook;
use crate::pose::{angles_to_matrix, apply};

/// Full beam angle of a head with no zoom channel.
pub const DEFAULT_BEAM_DEG: f32 = 25.0;

/// A beam in space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beam {
    /// Where the light leaves the head: `[x, y, z]`.
    pub origin: [f32; 3],
    /// Where it points, as a unit vector `[x, y, z]`.
    pub direction: [f32; 3],
    /// Half of the cone angle, `1..=80`.
    pub half_angle_deg: f32,
}

/// Where a beam lights the floor: an ellipse, longer along the beam.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloorPool {
    /// Center of the ellipse from the point of the floor under the head,
    /// `[x, y]`. It is a little farther than where the axis of the beam lands.
    pub offset_m: [f32; 2],
    /// Half axis along the direction of the beam on the plan.
    pub along_m: f32,
    /// Half axis across it.
    pub across_m: f32,
}

/// A cone this close to grazing the floor has no pool (it would not close).
const MIN_CLOSED_CONE: f32 = 1e-3;

/// A beam seen from above.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanBeam {
    /// Direction on the plan, in `0..360`, clockwise from "towards the audience".
    pub dir_deg: f32,
    /// How much of the beam is seen from above, `0..=1`: 1 lying level, 0
    /// straight down or up. The view multiplies it by the length it draws.
    pub reach: f32,
    /// Half of the cone angle, `1..=80`.
    pub half_angle_deg: f32,
    /// Angle below the horizontal, `-90..=90`: positive points at the floor.
    pub elevation_deg: f32,
    /// Where it lights the floor, if it does.
    pub pool: Option<FloorPool>,
}

fn wrap360(a: f32) -> f32 {
    let r = a.rem_euclid(360.0);
    if r.is_finite() {
        r
    } else {
        0.0
    }
}

/// The beam of a head in space, or `None` when there is none to draw: the
/// head is dark, its shutter is closed, or it cannot move (no pan and no
/// tilt: a par is drawn by its glyph alone).
///
/// At tilt 0, the center of its range, the beam leaves along the mount axis:
/// straight down for a `Hung` head, straight up for a `Standing` one. Tilt
/// leans it towards the heading `rotation + pan` (the other way when
/// negative); past 90° a hung head points above the horizontal.
pub fn beam_in_space(placement: &StagePlacement, look: &HeadLook) -> Option<Beam> {
    if look.pan_deg.is_none() && look.tilt_deg.is_none() {
        return None;
    }
    lit_beam(placement, look)
}

/// The beam of any lit head, a fixed one (a par, a bar) included: it points
/// along its mount axis, as a moving head does at the center of its range.
/// A view that draws the light in space (the 3D view) uses this one; the
/// plan keeps [`beam_in_space`], which draws a fixed head by its glyph alone.
pub fn beam_of_lit_head(placement: &StagePlacement, look: &HeadLook) -> Option<Beam> {
    lit_beam(placement, look)
}

fn lit_beam(placement: &StagePlacement, look: &HeadLook) -> Option<Beam> {
    if !look.shutter_open || look.intensity <= 0.0 {
        return None;
    }
    let pan = look.pan_deg.unwrap_or(0.0);
    let tilt = look.tilt_deg.unwrap_or(0.0);
    let p = placement;
    if ![
        pan,
        tilt,
        p.rotation_deg,
        p.pitch_deg,
        p.roll_deg,
        p.x_m,
        p.y_m,
        p.height_m,
    ]
    .iter()
    .all(|v| v.is_finite())
    {
        return None;
    }
    let up = match p.mount {
        Mount::Hung => -1.0,
        Mount::Standing => 1.0,
    };
    // The direction for a level fixture turned by `pan` (the yaw is added
    // below), then the whole pose: yaw, pitch and roll.
    let (pan_sin, pan_cos) = pan.to_radians().sin_cos();
    let (level, vertical) = tilt.to_radians().sin_cos();
    let level_dir = [-pan_sin * level, pan_cos * level, up * vertical];
    let direction = apply(
        &angles_to_matrix(p.rotation_deg, p.pitch_deg, p.roll_deg),
        level_dir,
    );
    let half = look
        .beam_deg
        .filter(|b| b.is_finite())
        .unwrap_or(DEFAULT_BEAM_DEG)
        / 2.0;
    Some(Beam {
        origin: [p.x_m, p.y_m, p.height_m.max(0.0)],
        direction,
        half_angle_deg: half.clamp(1.0, 80.0),
    })
}

impl Beam {
    /// The beam seen from above.
    pub fn on_plan(&self) -> PlanBeam {
        let [dx, dy, dz] = self.direction;
        let reach = dx.hypot(dy).min(1.0);
        PlanBeam {
            dir_deg: wrap360((-dx).atan2(dy).to_degrees()),
            reach,
            half_angle_deg: self.half_angle_deg,
            elevation_deg: (-dz).clamp(-1.0, 1.0).asin().to_degrees(),
            pool: self.floor_pool(),
        }
    }

    /// Where the cone meets the floor, or `None` when it does not close on it:
    /// the beam points up, or its upper edge is level or higher.
    pub fn floor_pool(&self) -> Option<FloorPool> {
        let [dx, dy, dz] = self.direction;
        let height = self.origin[2];
        // Cosine of the angle from straight down.
        let down = -dz;
        let (sin_half, cos_half) = self.half_angle_deg.to_radians().sin_cos();
        // cos² of the half angle − sin² of the angle from straight down.
        let k = cos_half * cos_half - (dx * dx + dy * dy);
        if down <= 0.0 || k <= MIN_CLOSED_CONE {
            return None;
        }
        let shift = height * down / k;
        Some(FloorPool {
            offset_m: [dx * shift, dy * shift],
            along_m: height * cos_half * sin_half / k,
            across_m: height * sin_half / k.sqrt(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use klight_model::FixtureId;

    fn placed(rotation_deg: f32, mount: Mount) -> StagePlacement {
        StagePlacement {
            fixture: FixtureId(1),
            x_m: 2.0,
            y_m: 3.0,
            height_m: 5.0,
            rotation_deg,
            mount,
            pitch_deg: 0.0,
            roll_deg: 0.0,
        }
    }

    fn look(pan: f32, tilt: f32) -> HeadLook {
        HeadLook {
            pan_deg: Some(pan),
            tilt_deg: Some(tilt),
            ..HeadLook::default()
        }
    }

    fn plan(p: &StagePlacement, l: &HeadLook) -> Option<PlanBeam> {
        beam_in_space(p, l).map(|b| b.on_plan())
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    fn pool(p: &StagePlacement, l: &HeadLook) -> Option<FloorPool> {
        beam_in_space(p, l).and_then(|b| b.floor_pool())
    }

    #[test]
    fn a_hung_head_at_rest_lights_the_floor_under_itself() {
        let b = beam_in_space(&placed(0.0, Mount::Hung), &look(0.0, 0.0)).unwrap();
        assert_eq!(b.origin, [2.0, 3.0, 5.0]);
        let [x, y, z] = b.direction;
        assert!(near(x, 0.0) && near(y, 0.0) && near(z, -1.0), "{b:?}");
        let spot = 5.0 * (DEFAULT_BEAM_DEG / 2.0).to_radians().tan();
        let s = b.floor_pool().unwrap();
        assert!(
            near(s.offset_m[0], 0.0) && near(s.offset_m[1], 0.0),
            "{s:?}"
        );
        assert!(near(s.along_m, spot) && near(s.across_m, spot), "{s:?}");
    }

    #[test]
    fn a_tilted_head_lights_the_floor_away_from_itself() {
        // 45° at 5 m: the axis lands 5 m away, towards the audience.
        let s = pool(&placed(0.0, Mount::Hung), &look(0.0, 45.0)).unwrap();
        // The edges of the cone land at h·tan(45° ∓ half).
        let half = DEFAULT_BEAM_DEG / 2.0;
        let near_edge = 5.0 * (45.0 - half).to_radians().tan();
        let far_edge = 5.0 * (45.0 + half).to_radians().tan();
        assert!(near(s.offset_m[0], 0.0), "{s:?}");
        assert!(near(s.offset_m[1], (near_edge + far_edge) / 2.0), "{s:?}");
        assert!(near(s.along_m, (far_edge - near_edge) / 2.0), "{s:?}");
        assert!(s.along_m > s.across_m, "{s:?}");
        // The pool follows the heading: turned 90°, it is to the left.
        let s = pool(&placed(90.0, Mount::Hung), &look(0.0, 45.0)).unwrap();
        assert!(s.offset_m[0] < -5.0 && near(s.offset_m[1], 0.0), "{s:?}");
    }

    #[test]
    fn there_is_no_pool_when_the_cone_does_not_close_on_the_floor() {
        let hung = placed(0.0, Mount::Hung);
        // Upper edge level or higher, level, and upwards.
        for tilt in [80.0, 90.0, 135.0] {
            assert_eq!(pool(&hung, &look(0.0, tilt)), None, "{tilt}");
        }
        let stand = placed(0.0, Mount::Standing);
        assert_eq!(pool(&stand, &look(0.0, 0.0)), None);
        // A standing head turned past the horizontal lights the floor.
        assert!(pool(&stand, &look(0.0, 135.0)).is_some());
    }

    #[test]
    fn at_the_center_of_tilt_a_head_points_along_its_mount_axis() {
        let hung = beam_in_space(&placed(0.0, Mount::Hung), &look(0.0, 0.0)).unwrap();
        assert!(near(hung.direction[2], -1.0), "{hung:?}");
        let stand = beam_in_space(&placed(0.0, Mount::Standing), &look(0.0, 0.0)).unwrap();
        assert!(near(stand.direction[2], 1.0), "{stand:?}");
    }

    #[test]
    fn the_direction_is_a_unit_vector() {
        for (pan, tilt) in [(0.0, 0.0), (37.0, 20.0), (-200.0, 135.0), (90.0, -60.0)] {
            let b = beam_in_space(&placed(15.0, Mount::Standing), &look(pan, tilt)).unwrap();
            let [x, y, z] = b.direction;
            assert!(near(x * x + y * y + z * z, 1.0), "{b:?}");
        }
    }

    #[test]
    fn pan_turns_the_beam_from_the_rotation_of_the_fixture() {
        let b = plan(&placed(0.0, Mount::Hung), &look(0.0, 90.0)).unwrap();
        assert!(near(b.dir_deg, 0.0) && near(b.reach, 1.0), "{b:?}");
        let b = plan(&placed(90.0, Mount::Hung), &look(-135.0, 90.0)).unwrap();
        assert!(near(b.dir_deg, 315.0), "{b:?}");
    }

    #[test]
    fn tilt_shows_more_of_the_beam_seen_from_above() {
        let down = plan(&placed(0.0, Mount::Hung), &look(0.0, 0.0)).unwrap();
        let some = plan(&placed(0.0, Mount::Hung), &look(0.0, 30.0)).unwrap();
        assert!(near(down.reach, 0.0) && near(down.elevation_deg, 90.0));
        assert!(
            near(some.reach, 0.5) && near(some.elevation_deg, 60.0),
            "{some:?}"
        );
    }

    #[test]
    fn a_negative_tilt_leans_the_beam_the_other_way() {
        let b = plan(&placed(0.0, Mount::Hung), &look(0.0, -30.0)).unwrap();
        assert!(
            near(b.dir_deg, 180.0) && near(b.elevation_deg, 60.0),
            "{b:?}"
        );
    }

    #[test]
    fn past_the_horizontal_a_hung_head_points_up() {
        let b = plan(&placed(0.0, Mount::Hung), &look(0.0, 120.0)).unwrap();
        assert!(
            near(b.dir_deg, 0.0) && near(b.elevation_deg, -30.0),
            "{b:?}"
        );
    }

    #[test]
    fn a_standing_head_points_up_where_a_hung_one_points_down() {
        let hung = plan(&placed(0.0, Mount::Hung), &look(0.0, 30.0)).unwrap();
        let stand = plan(&placed(0.0, Mount::Standing), &look(0.0, 30.0)).unwrap();
        assert!(near(hung.elevation_deg, 60.0) && near(stand.elevation_deg, -60.0));
        assert!(near(hung.reach, stand.reach) && near(hung.dir_deg, stand.dir_deg));
    }

    #[test]
    fn the_cone_follows_the_zoom_and_stays_in_range() {
        let half = |beam: Option<f32>| {
            let l = HeadLook {
                beam_deg: beam,
                ..look(0.0, 0.0)
            };
            beam_in_space(&placed(0.0, Mount::Hung), &l).map_or(-1.0, |b| b.half_angle_deg)
        };
        assert!(near(half(None), DEFAULT_BEAM_DEG / 2.0));
        assert!(near(half(Some(10.0)), 5.0));
        assert!(near(half(Some(0.0)), 1.0));
        assert!(near(half(Some(400.0)), 80.0));
    }

    #[test]
    fn nothing_is_drawn_for_a_dark_closed_or_fixed_head() {
        let p = placed(0.0, Mount::Hung);
        let mut dark = look(0.0, 0.0);
        dark.intensity = 0.0;
        assert!(beam_in_space(&p, &dark).is_none());
        let mut closed = look(0.0, 0.0);
        closed.shutter_open = false;
        assert!(beam_in_space(&p, &closed).is_none());
        assert!(beam_in_space(&p, &HeadLook::default()).is_none());
        assert!(beam_in_space(&p, &look(f32::NAN, 0.0)).is_none());
    }

    #[test]
    fn a_head_hung_on_its_side_points_along_the_floor_at_the_center() {
        let mut p = placed(0.0, Mount::Hung);
        p.pitch_deg = 90.0;
        let b = beam_in_space(&p, &look(0.0, 0.0)).unwrap();
        let [x, y, z] = b.direction;
        assert!(near(x, 0.0) && near(y.abs(), 1.0) && near(z, 0.0), "{b:?}");
        // Whatever the pose, the center of the range lies on the mount axis
        // and the direction stays a unit vector.
        for (yaw, pitch, roll) in [(20.0, 35.0, -50.0), (-90.0, 90.0, 10.0)] {
            p.rotation_deg = yaw;
            p.pitch_deg = pitch;
            p.roll_deg = roll;
            let axis = apply(&angles_to_matrix(yaw, pitch, roll), [0.0, 0.0, -1.0]);
            let b = beam_in_space(&p, &look(0.0, 0.0)).unwrap();
            assert!(
                near(b.direction[0], axis[0])
                    && near(b.direction[1], axis[1])
                    && near(b.direction[2], axis[2]),
                "{b:?}"
            );
            let b = beam_in_space(&p, &look(33.0, 47.0)).unwrap();
            let [x, y, z] = b.direction;
            assert!(near(x * x + y * y + z * z, 1.0), "{b:?}");
        }
    }

    #[test]
    fn a_fixed_head_has_a_beam_in_space_along_its_mount_axis_but_none_on_the_plan() {
        let fixed = HeadLook::default();
        let lit = HeadLook {
            intensity: 1.0,
            shutter_open: true,
            ..fixed
        };
        let p = placed(0.0, Mount::Hung);
        assert!(beam_in_space(&p, &lit).is_none());
        let b = beam_of_lit_head(&p, &lit).unwrap();
        assert!(near(b.direction[2], -1.0), "{b:?}");
        let mut dark = lit;
        dark.intensity = 0.0;
        assert!(beam_of_lit_head(&p, &dark).is_none());
    }

    #[test]
    fn a_head_with_only_pan_or_only_tilt_still_has_a_beam() {
        let l = HeadLook {
            pan_deg: Some(10.0),
            ..HeadLook::default()
        };
        assert!(beam_in_space(&placed(0.0, Mount::Hung), &l).is_some());
    }
}
