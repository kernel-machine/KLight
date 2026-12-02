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

use klight_model::StagePlacement;

use crate::decode::HeadLook;
use crate::pose::{apply, fixture_pose};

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
/// leans it towards the heading `rotation + pan` for a standing head and
/// `rotation − pan` for a hung one, which is the standing head turned over
/// (the other way when negative); past 90° a hung head points above the
/// horizontal. The beam turns with the body: it is the pose of
/// [`fixture_pose`] applied to the direction in the frame of the head.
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

/// Slack, in degrees, when a pan or tilt is compared with the range of its
/// channel (a head with no pan can still be aimed straight ahead).
const RANGE_SLACK_DEG: f32 = 0.5;

/// Pan and tilt, in degrees from the center, that make a head point at
/// `target` (`[x, y, z]` in metres): the inverse of [`beam_in_space`] (SPEC
/// §17 *3D pointing*).
///
/// `pan_range_deg` and `tilt_range_deg` are the total travel of the channels
/// (0 for a channel the head does not have: its angle must then come out 0).
/// A direction has two writings, `(pan, tilt)` and `(pan ± 180°, -tilt)`, and
/// a wide pan has more; the one inside the ranges and closest to `previous`
/// is chosen, so the head turns the shortest way. `None` when the target is
/// at the head itself, a value is not finite, or no writing fits the ranges.
///
/// `pivot` is where the beam turns, from the mounting point (stage axes,
/// metres): the tilt axis of a moving head, shifted by its cell. The beam
/// drawn from the lens lies on a line through it, so aiming from there hits
/// the target exactly; `[0.0; 3]` aims from the mounting point.
pub fn solve_pan_tilt(
    placement: &StagePlacement,
    pivot: [f32; 3],
    pan_range_deg: f32,
    tilt_range_deg: f32,
    target: [f32; 3],
    previous: (f32, f32),
) -> Option<(f32, f32)> {
    let p = placement;
    let finite = [
        p.rotation_deg,
        p.pitch_deg,
        p.roll_deg,
        p.x_m,
        p.y_m,
        p.height_m,
        pan_range_deg,
        tilt_range_deg,
        previous.0,
        previous.1,
        target[0],
        target[1],
        target[2],
        pivot[0],
        pivot[1],
        pivot[2],
    ]
    .iter()
    .all(|v| v.is_finite());
    if !finite {
        return None;
    }
    // The same pose the beam is computed from: mount, yaw, pitch and roll.
    let pose = fixture_pose(p, None);
    let [tx, ty, tz] = target;
    let [px, py, pz] = pose.position;
    let [vx, vy, vz] = pivot;
    let world = [tx - px - vx, ty - py - vy, tz - pz - vz];
    let len = (world[0] * world[0] + world[1] * world[1] + world[2] * world[2]).sqrt();
    if len < 1e-4 {
        return None;
    }
    // Into the frame of the head: the inverse (transpose) of the pose.
    let m = pose.rotation;
    let col = |c: usize| {
        let at = |r: usize| m.get(r).and_then(|row| row.get(c)).copied().unwrap_or(0.0);
        (at(0) * world[0] + at(1) * world[1] + at(2) * world[2]) / len
    };
    let (lx, ly, lz) = (col(0), col(1), col(2));
    let level = lx.hypot(ly);
    let tilt = level.atan2(lz).to_degrees();
    // Straight along the pan axis: any pan will do, keep the one it has.
    let pan = if level < 1e-5 {
        previous.0
    } else {
        (-lx).atan2(ly).to_degrees()
    };
    let fits = |angle: f32, range: f32| angle.abs() <= range.max(0.0) / 2.0 + RANGE_SLACK_DEG;
    let mut best: Option<((f32, f32), f32)> = None;
    for (base_pan, base_tilt) in [(pan, tilt), (pan + 180.0, -tilt)] {
        for turns in -2..=2 {
            let (a, b) = (base_pan + 360.0 * turns as f32, base_tilt);
            if !fits(a, pan_range_deg) || !fits(b, tilt_range_deg) {
                continue;
            }
            let cost = (a - previous.0).abs() + (b - previous.1).abs();
            if best.is_none_or(|(_, c)| cost < c) {
                best = Some(((a, b), cost));
            }
        }
    }
    best.map(|(angles, _)| angles)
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
    // The direction in the frame of the head (pan turns it about the pan
    // axis, tilt leans it from that axis), then the whole pose: mount, yaw,
    // pitch and roll. Body and beam share one transform.
    let pose = fixture_pose(p, None);
    let (pan_sin, pan_cos) = pan.to_radians().sin_cos();
    let (lean, along) = tilt.to_radians().sin_cos();
    let direction = apply(&pose.rotation, [-pan_sin * lean, pan_cos * lean, along]);
    let half = look
        .beam_deg
        .filter(|b| b.is_finite())
        .unwrap_or(DEFAULT_BEAM_DEG)
        / 2.0;
    Some(Beam {
        origin: pose.position,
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
    use crate::pose::angles_to_matrix;
    use klight_model::{FixtureId, Mount};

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
        // A hung head is turned over: seen from above, pan turns it the
        // other way (rotation − pan).
        let b = plan(&placed(90.0, Mount::Hung), &look(-135.0, 90.0)).unwrap();
        assert!(near(b.dir_deg, 225.0), "{b:?}");
        let b = plan(&placed(90.0, Mount::Standing), &look(-135.0, 90.0)).unwrap();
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

    /// The beam in the frame of the head (`x` right, `y` forward, `z` the
    /// pan axis), as a 3D view turns it with the body.
    fn in_head_frame(pan: f32, tilt: f32) -> [f32; 3] {
        let (ps, pc) = pan.to_radians().sin_cos();
        let (ts, tc) = tilt.to_radians().sin_cos();
        [-ps * ts, pc * ts, tc]
    }

    #[test]
    fn the_beam_turns_with_the_body_of_the_head() {
        // Regression: a hung head panned its beam the opposite way from the
        // rotation of its pose, so body and beam disagreed in a 3D view.
        for mount in [Mount::Hung, Mount::Standing] {
            for (yaw, pitch, roll) in [(0.0, 0.0, 0.0), (30.0, 20.0, -40.0), (-90.0, 90.0, 0.0)] {
                let mut p = placed(yaw, mount);
                p.pitch_deg = pitch;
                p.roll_deg = roll;
                let pose = crate::pose::fixture_pose(&p, None);
                for (pan, tilt) in [(90.0, 45.0), (-37.0, 120.0), (200.0, -30.0)] {
                    let b = beam_in_space(&p, &look(pan, tilt)).unwrap();
                    let want = apply(&pose.rotation, in_head_frame(pan, tilt));
                    assert!(
                        (0..3).all(|i| near(b.direction[i], want[i])),
                        "{mount:?} {yaw} {pitch} {roll} {pan} {tilt}: {b:?} vs {want:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn equivalent_writings_give_the_same_beam() {
        let mut hung = placed(25.0, Mount::Hung);
        hung.roll_deg = 180.0;
        let stand = placed(25.0, Mount::Standing);
        for (pan, tilt) in [(90.0, 45.0), (-150.0, 80.0)] {
            let a = beam_in_space(&hung, &look(pan, tilt)).unwrap();
            let b = beam_in_space(&stand, &look(pan, tilt)).unwrap();
            assert!(
                (0..3).all(|i| near(a.direction[i], b.direction[i])),
                "{a:?} {b:?}"
            );
        }
    }

    #[test]
    fn the_beam_starts_where_the_body_is() {
        let mut p = placed(0.0, Mount::Standing);
        p.height_m = -1.0;
        let b = beam_in_space(&p, &look(0.0, 0.0)).unwrap();
        assert_eq!(b.origin, crate::pose::fixture_pose(&p, None).position);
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

    fn aims_at(p: &StagePlacement, pan: f32, tilt: f32, target: [f32; 3]) -> bool {
        let b = beam_in_space(p, &look(pan, tilt)).unwrap();
        let w = [
            target[0] - b.origin[0],
            target[1] - b.origin[1],
            target[2] - b.origin[2],
        ];
        let n = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
        let dot = (w[0] * b.direction[0] + w[1] * b.direction[1] + w[2] * b.direction[2]) / n;
        dot > 0.99999
    }

    #[test]
    fn the_solved_angles_point_the_beam_at_the_target() {
        let targets = [
            [2.0, 3.0, 0.0],
            [6.0, 1.0, 0.0],
            [-3.0, 9.0, 0.5],
            [2.0, 3.5, 1.0],
            [4.0, 3.0, 8.0],
        ];
        let mut solved = 0;
        for mount in [Mount::Hung, Mount::Standing] {
            for (rotation, pitch, roll) in [(0.0, 0.0, 0.0), (35.0, 0.0, 0.0), (-120.0, 20.0, 10.0)]
            {
                let mut p = placed(rotation, mount);
                p.pitch_deg = pitch;
                p.roll_deg = roll;
                for t in targets {
                    // A hung head cannot point far above its own height, nor a
                    // standing one far below: those targets have no solution.
                    if let Some((pan, tilt)) =
                        solve_pan_tilt(&p, [0.0; 3], 540.0, 270.0, t, (0.0, 0.0))
                    {
                        assert!(aims_at(&p, pan, tilt, t), "{mount:?} {rotation} {t:?}");
                        solved += 1;
                    }
                }
            }
        }
        assert!(solved >= 15, "only {solved} of 30 targets were reachable");
    }

    #[test]
    fn straight_below_a_hung_head_is_the_center() {
        let p = placed(0.0, Mount::Hung);
        let (pan, tilt) =
            solve_pan_tilt(&p, [0.0; 3], 540.0, 270.0, [2.0, 3.0, 0.0], (30.0, 0.0)).unwrap();
        assert!(near(tilt, 0.0), "{tilt}");
        // Any pan points straight down: the one it already has is kept.
        assert!(near(pan, 30.0), "{pan}");
    }

    #[test]
    fn a_target_ahead_of_a_hung_head_leans_towards_it() {
        // 5 m up, 5 m towards the audience: 45°, pan 0 (the heading of tilt).
        let p = placed(0.0, Mount::Hung);
        let (pan, tilt) =
            solve_pan_tilt(&p, [0.0; 3], 540.0, 270.0, [2.0, 8.0, 0.0], (0.0, 0.0)).unwrap();
        assert!(near(pan, 0.0) && near(tilt, 45.0), "{pan} {tilt}");
    }

    #[test]
    fn the_writing_closest_to_the_previous_angles_is_chosen() {
        let p = placed(0.0, Mount::Hung);
        let t = [2.0, 8.0, 0.0];
        // Coming from the back side of the range it flips instead of spinning.
        let (pan, tilt) = solve_pan_tilt(&p, [0.0; 3], 540.0, 270.0, t, (180.0, -45.0)).unwrap();
        assert!(near(pan, 180.0) && near(tilt, -45.0), "{pan} {tilt}");
        assert!(aims_at(&p, pan, tilt, t));
    }

    #[test]
    fn the_ranges_decide_which_writing_is_reachable() {
        let p = placed(0.0, Mount::Hung);
        // Behind the head (towards the stage back), pan ±90° only: the flipped
        // writing with a negative tilt is the only one inside the ranges.
        let t = [2.0, -2.0, 0.0];
        let (pan, tilt) = solve_pan_tilt(&p, [0.0; 3], 180.0, 270.0, t, (0.0, 0.0)).unwrap();
        assert!(pan.abs() <= 90.5 && tilt.abs() <= 135.5, "{pan} {tilt}");
        assert!(aims_at(&p, pan, tilt, t));
        // Not enough tilt for either writing.
        assert!(solve_pan_tilt(&p, [0.0; 3], 180.0, 60.0, t, (0.0, 0.0)).is_none());
    }

    #[test]
    fn a_head_with_no_pan_is_only_aimed_in_its_own_plane() {
        let p = placed(0.0, Mount::Hung);
        let ahead = [2.0, 8.0, 0.0];
        assert!(solve_pan_tilt(&p, [0.0; 3], 0.0, 270.0, ahead, (0.0, 0.0)).is_some());
        assert!(solve_pan_tilt(&p, [0.0; 3], 0.0, 270.0, [8.0, 3.0, 0.0], (0.0, 0.0)).is_none());
    }

    #[test]
    fn nothing_is_solved_for_a_target_at_the_head_or_a_bad_number() {
        let p = placed(0.0, Mount::Hung);
        assert!(solve_pan_tilt(&p, [0.0; 3], 540.0, 270.0, [2.0, 3.0, 5.0], (0.0, 0.0)).is_none());
        assert!(
            solve_pan_tilt(&p, [0.0; 3], 540.0, 270.0, [f32::NAN, 0.0, 0.0], (0.0, 0.0)).is_none()
        );
    }

    #[test]
    fn the_beam_drawn_from_the_lens_of_a_cell_hits_the_target() {
        use crate::pose::{fixture_pose, head_frames, lens_offset, HEAD_PIVOT_M};
        // A turned, tilted head, the second cell of a fixture, a bigger model:
        // its beam turns about the tilt axis, not about the mounting point.
        let mut p = placed(35.0, Mount::Hung);
        p.pitch_deg = 20.0;
        let pose = fixture_pose(&p, None);
        let scale = 1.4;
        let r = pose.rotation;
        let cell = [r[0][0] * 0.15, r[1][0] * 0.15, r[2][0] * 0.15];
        let pivot = [0, 1, 2].map(|k| cell[k] + r[k][2] * HEAD_PIVOT_M * scale);
        for t in [[2.0, 8.0, 0.0], [5.0, 1.0, 0.0], [0.5, 4.0, 1.5]] {
            let (pan, tilt) = solve_pan_tilt(&p, pivot, 540.0, 270.0, t, (0.0, 0.0)).unwrap();
            let (yoke, head) = head_frames(&pose, pan, tilt);
            let lens = lens_offset(&yoke, &head, scale);
            let origin = [0, 1, 2].map(|k| pose.position[k] + cell[k] + lens[k]);
            let dir = [head[0][2], head[1][2], head[2][2]];
            let w = [0, 1, 2].map(|k| t[k] - origin[k]);
            let n = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
            let dot = (w[0] * dir[0] + w[1] * dir[1] + w[2] * dir[2]) / n;
            assert!(dot > 0.99999, "{t:?}: {dot}");
        }
    }
}
