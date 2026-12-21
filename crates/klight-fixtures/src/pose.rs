//! Where a fixture is in space and how it is turned (SPEC §7.8).
//!
//! A placement gives the mounting point and three Euler angles. This module
//! is the only place that turns them into a rotation matrix and back, so
//! every view (the 2D plan, the 3D view, 3D pointing later) agrees.
//!
//! Axes, in metres: `x` grows to the right of the plan, `y` towards the
//! audience, `z` up from the floor. The angles are in degrees.
//!
//! The order is yaw → pitch → roll, each about the axis the previous one
//! left (intrinsic): yaw about `z` (`rotation_deg`, the same sense as pan),
//! pitch about the resulting right-hand axis `x`, roll about the resulting
//! forward axis `y`. As a matrix, `R = Rz(yaw) · Rx(pitch) · Ry(roll)`.
//! They are relative to the mount: a `Hung` head is the `Standing` one
//! turned 180° about its forward axis, so `Hung` with a roll of 180° and
//! `Standing` have the same pose.

use klight_model::{Mount, Physical, StagePlacement};

/// A rotation matrix, by rows.
pub type Mat3 = [[f32; 3]; 3];

pub const IDENTITY: Mat3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Where a fixture is: the mounting point, the turn of its body, its size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// The mounting point (where the yoke or the bracket attaches), `[x, y, z]`;
    /// `z` is never below the floor.
    pub position: [f32; 3],
    /// Turns the frame of the head into the frame of the stage. In the frame
    /// of the head `x` is to the right, `y` forward and `z` along the beam
    /// at tilt 0 (the pan axis).
    pub rotation: Mat3,
    /// Size of the body `[width, depth, height]`, in metres; 0 when the
    /// definition does not say (the view draws a default one).
    pub body_m: [f32; 3],
}

/// Distance between the cells of a multi-head fixture, in metres.
pub const CELL_SPACING_M: f32 = 0.3;

/// A row of cells is upright when less than this much of it is seen from
/// above (about 6° from the vertical).
const UPRIGHT_ROW: f32 = 0.1;

/// How far cell `head` of `heads` is along the row, from its middle, in metres.
fn cell_distance(head: u16, heads: u16) -> f32 {
    if heads <= 1 {
        return 0.0;
    }
    (f32::from(head) - f32::from(heads - 1) / 2.0) * CELL_SPACING_M
}

impl Pose {
    /// The forward axis of the head seen from above, `[x, y]`: where tilt
    /// leans the beam at pan 0. Its length is how much of it is seen from
    /// above (0 when it is vertical).
    pub fn forward_on_plan(&self) -> [f32; 2] {
        let [r0, r1, _] = &self.rotation;
        [r0[1], r1[1]]
    }

    /// Where the plan draws cell `head` of `heads` from the mounting point,
    /// `[x, y]` in metres: the row of cells is laid flat, at its full length,
    /// in the direction it has seen from above. A plain top view would put the
    /// cells of an upright bar one over the other. An upright row has no
    /// direction from above: its highest cell goes to the top of the plan.
    pub fn cell_offset_on_plan(&self, head: u16, heads: u16) -> [f32; 2] {
        if heads <= 1 {
            return [0.0; 2];
        }
        let off = cell_distance(head, heads);
        let [r0, r1, r2] = &self.rotation;
        let seen = r0[0].hypot(r1[0]);
        if seen < UPRIGHT_ROW {
            [0.0, if r2[0] < 0.0 { off } else { -off }]
        } else {
            [r0[0] / seen * off, r1[0] / seen * off]
        }
    }

    /// Where cell `head` of `heads` is from the mounting point, in space
    /// (`[x, y, z]` metres, stage axes): spread along the width of the body,
    /// centred on the mounting point. Zero for a single head.
    pub fn cell_offset(&self, head: u16, heads: u16) -> [f32; 3] {
        let off = cell_distance(head, heads);
        let [r0, r1, r2] = &self.rotation;
        [r0[0] * off, r1[0] * off, r2[0] * off]
    }
}

/// The pose of a placed fixture. `physical` is the one of its definition.
pub fn fixture_pose(placement: &StagePlacement, physical: Option<&Physical>) -> Pose {
    let user = angles_to_matrix(
        placement.rotation_deg,
        placement.pitch_deg,
        placement.roll_deg,
    );
    let rotation = match placement.mount {
        Mount::Standing => user,
        // 180° about the forward axis.
        Mount::Hung => mul(
            &user,
            &[[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]],
        ),
    };
    let mm = |v: f32| {
        if v.is_finite() && v > 0.0 {
            v / 1000.0
        } else {
            0.0
        }
    };
    let body_m = physical.map_or([0.0; 3], |p| {
        [mm(p.width_mm), mm(p.depth_mm), mm(p.height_mm)]
    });
    Pose {
        // Nothing is placed below the floor.
        position: [placement.x_m, placement.y_m, placement.height_m.max(0.0)],
        rotation,
        body_m,
    }
}

/// The two turning parts of a moving head, as rotations into the frame of
/// the stage (SPEC §7.8): the yoke, turned by `pan_deg` about the pan axis,
/// and the head, which the yoke carries and tilts by `tilt_deg`. The `z` axis
/// of the head frame is the beam, so the head's third column is the
/// direction of [`crate::beam_in_space`].
pub fn head_frames(pose: &Pose, pan_deg: f32, tilt_deg: f32) -> (Mat3, Mat3) {
    let yoke = mul(&pose.rotation, &angles_to_matrix(pan_deg, 0.0, 0.0));
    let head = mul(&yoke, &angles_to_matrix(0.0, -tilt_deg, 0.0));
    (yoke, head)
}

/// Where a moving head turns about its tilt axis, along the pan axis from the
/// mounting point (metres, at scale 1; see [`model_scale`]).
pub const HEAD_PIVOT_M: f32 = 0.24;
/// From the tilt axis to the lens, along the beam (metres, at scale 1).
pub const HEAD_LENS_M: f32 = 0.1875;
/// The height of a moving head the model is made for (metres).
pub const MODEL_HEIGHT_M: f32 = 0.45;

/// How much the model of a moving head is scaled for a body `height_m` high
/// (1 when the definition does not say): `0.6..=2.5` times the standard one.
pub fn model_scale(height_m: f32) -> f32 {
    if height_m.is_finite() && height_m > 0.0 {
        (height_m / MODEL_HEIGHT_M).clamp(0.6, 2.5)
    } else {
        1.0
    }
}

/// From the mounting point to the lens of a moving head, in the stage axes:
/// the yoke carries the tilt axis (along its `z`), the head carries the lens
/// (along its `z`, the beam). Where the beam leaves the head.
pub fn lens_offset(yoke: &Mat3, head: &Mat3, scale: f32) -> [f32; 3] {
    let z = |m: &Mat3, r: usize| m.get(r).and_then(|row| row.get(2)).copied().unwrap_or(0.0);
    [0, 1, 2].map(|r| (z(yoke, r) * HEAD_PIVOT_M + z(head, r) * HEAD_LENS_M) * scale)
}

/// `count` points evenly spaced from `start` to `end`, both included: heads
/// spread along a truss. One point is placed at `start`; none gives none.
/// Spacing along a line that is not finite gives the start for all.
pub fn layout_line(count: usize, start: [f32; 3], end: [f32; 3]) -> Vec<[f32; 3]> {
    let steps = count.saturating_sub(1);
    (0..count)
        .map(|i| {
            let t = if steps == 0 {
                0.0
            } else {
                i as f32 / steps as f32
            };
            let at = |a: f32, b: f32| {
                let v = a + (b - a) * t;
                if v.is_finite() {
                    v
                } else {
                    a
                }
            };
            [
                at(start[0], end[0]),
                at(start[1], end[1]),
                at(start[2], end[2]),
            ]
        })
        .collect()
}

/// `a · b`.
pub fn mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let [a0, a1, a2] = a;
    let [b0, b1, b2] = b;
    let row = |r: &[f32; 3]| {
        [
            r[0] * b0[0] + r[1] * b1[0] + r[2] * b2[0],
            r[0] * b0[1] + r[1] * b1[1] + r[2] * b2[1],
            r[0] * b0[2] + r[1] * b1[2] + r[2] * b2[2],
        ]
    };
    [row(a0), row(a1), row(a2)]
}

/// `m · v`.
pub fn apply(m: &Mat3, v: [f32; 3]) -> [f32; 3] {
    let [r0, r1, r2] = m;
    let dot = |r: &[f32; 3]| r[0] * v[0] + r[1] * v[1] + r[2] * v[2];
    [dot(r0), dot(r1), dot(r2)]
}

/// `Rz(yaw) · Rx(pitch) · Ry(roll)`, angles in degrees.
pub fn angles_to_matrix(yaw_deg: f32, pitch_deg: f32, roll_deg: f32) -> Mat3 {
    let (sy, cy) = yaw_deg.to_radians().sin_cos();
    let (sp, cp) = pitch_deg.to_radians().sin_cos();
    let (sr, cr) = roll_deg.to_radians().sin_cos();
    [
        [cy * cr - sy * sp * sr, -sy * cp, cy * sr + sy * sp * cr],
        [sy * cr + cy * sp * sr, cy * cp, sy * sr - cy * sp * cr],
        [-cp * sr, sp, cp * cr],
    ]
}

/// Brings an angle in degrees to `(-180, 180]`.
pub fn wrap180(a: f32) -> f32 {
    let r = a.rem_euclid(360.0);
    if !r.is_finite() {
        0.0
    } else if r > 180.0 {
        r - 360.0
    } else {
        r
    }
}

fn turn(a: f32, b: f32) -> f32 {
    wrap180(a - b).abs()
}

/// `(yaw, pitch, roll)` in degrees, in `(-180, 180]`, of a rotation matrix.
///
/// Every rotation has two writings (`yaw + 180°, 180° − pitch, roll + 180°`
/// is the other one) and, at a pitch of ±90° (gimbal lock), yaw and roll
/// only matter together. The one closest to `previous` is returned, and at
/// the lock the roll is kept as it was, so a value being dragged never
/// jumps. A matrix that is not a rotation gives angles of a near one.
pub fn matrix_to_angles(m: &Mat3, previous: [f32; 3]) -> [f32; 3] {
    let [prev_yaw, prev_pitch, prev_roll] = previous;
    let [[_, m01, _], [m10, m11, _], [m20, m21, m22]] = *m;
    let pitch = m21.clamp(-1.0, 1.0).asin().to_degrees();
    let cos_pitch = m21.clamp(-1.0, 1.0).acos().sin();
    let first = if cos_pitch > 1e-4 {
        [
            (-m01).atan2(m11).to_degrees(),
            pitch,
            (-m20).atan2(m22).to_degrees(),
        ]
    } else {
        // Gimbal lock: with `sin(pitch) = ±1`, `yaw + sign · roll` is what
        // the matrix fixes. Keep the roll and move the yaw.
        let sign = pitch.signum();
        let [[m00, _, _], ..] = *m;
        let sum = m10.atan2(m00).to_degrees();
        [sum - sign * prev_roll, pitch, prev_roll]
    };
    let second = [first[0] + 180.0, 180.0 - first[1], first[2] + 180.0];
    let distance =
        |a: &[f32; 3]| turn(a[0], prev_yaw) + turn(a[1], prev_pitch) + turn(a[2], prev_roll);
    let best = if distance(&second) < distance(&first) {
        second
    } else {
        first
    };
    best.map(wrap180)
}

#[cfg(test)]
mod tests {
    use super::*;
    use klight_model::FixtureId;
    use proptest::prelude::*;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    fn near3(a: [f32; 3], b: [f32; 3]) -> bool {
        near(a[0], b[0]) && near(a[1], b[1]) && near(a[2], b[2])
    }

    fn placed(mount: Mount, yaw: f32, pitch: f32, roll: f32) -> StagePlacement {
        StagePlacement {
            fixture: FixtureId(1),
            x_m: 1.0,
            y_m: 2.0,
            height_m: 5.0,
            rotation_deg: yaw,
            mount,
            pitch_deg: pitch,
            roll_deg: roll,
        }
    }

    #[test]
    fn a_hung_head_points_down_and_a_standing_one_up() {
        let hung = fixture_pose(&placed(Mount::Hung, 0.0, 0.0, 0.0), None);
        assert!(near3(
            apply(&hung.rotation, [0.0, 0.0, 1.0]),
            [0.0, 0.0, -1.0]
        ));
        let stand = fixture_pose(&placed(Mount::Standing, 0.0, 0.0, 0.0), None);
        assert!(near3(
            apply(&stand.rotation, [0.0, 0.0, 1.0]),
            [0.0, 0.0, 1.0]
        ));
        assert_eq!(hung.position, [1.0, 2.0, 5.0]);
    }

    #[test]
    fn a_head_hung_on_the_side_of_a_truss_points_along_the_floor() {
        // Pitch 90° leans the mount axis from down to the audience's side.
        let side = fixture_pose(&placed(Mount::Hung, 0.0, 90.0, 0.0), None);
        let axis = apply(&side.rotation, [0.0, 0.0, 1.0]);
        assert!(near(axis[2], 0.0), "{axis:?}");
        assert!(near3(axis, [0.0, 1.0, 0.0]) || near3(axis, [0.0, -1.0, 0.0]));
        // Yaw turns it about the vertical.
        let turned = fixture_pose(&placed(Mount::Hung, 90.0, 90.0, 0.0), None);
        let axis = apply(&turned.rotation, [0.0, 0.0, 1.0]);
        assert!(near(axis[1], 0.0) && near(axis[2], 0.0), "{axis:?}");
    }

    #[test]
    fn equivalent_writings_give_the_same_pose() {
        for (yaw, pitch) in [(0.0, 0.0), (35.0, 20.0), (-120.0, -40.0)] {
            let hung = fixture_pose(&placed(Mount::Hung, yaw, pitch, 180.0), None);
            let stand = fixture_pose(&placed(Mount::Standing, yaw, pitch, 0.0), None);
            for (a, b) in hung.rotation.iter().zip(&stand.rotation) {
                assert!(near3(*a, *b), "{hung:?} {stand:?}");
            }
        }
    }

    #[test]
    fn nothing_is_placed_below_the_floor() {
        let mut p = placed(Mount::Hung, 0.0, 0.0, 0.0);
        p.height_m = -1.0;
        assert!(near(fixture_pose(&p, None).position[2], 0.0));
    }

    #[test]
    fn the_plan_shows_where_tilt_leans_and_where_the_cells_are() {
        // Level, turned 90°: forward is to the left, cells along y.
        let turned = fixture_pose(&placed(Mount::Standing, 90.0, 0.0, 0.0), None);
        let [fx, fy] = turned.forward_on_plan();
        assert!(near(fx, -1.0) && near(fy, 0.0));
        let [cx, cy] = turned.cell_offset_on_plan(0, 3);
        assert!(near(cx, 0.0) && near(cy, -0.3));
        assert_eq!(turned.cell_offset_on_plan(0, 1), [0.0, 0.0]);
        // Hung on the side of a truss: the forward axis is vertical, so
        // nothing of it is seen from above.
        let side = fixture_pose(&placed(Mount::Hung, 0.0, 90.0, 0.0), None);
        let [fx, fy] = side.forward_on_plan();
        assert!(near(fx.hypot(fy), 0.0));
        // A hung head is turned over: its cells run the other way.
        let hung = fixture_pose(&placed(Mount::Hung, 0.0, 0.0, 0.0), None);
        let [cx, _] = hung.cell_offset_on_plan(0, 2);
        assert!(near(cx, 0.15));
    }

    #[test]
    fn the_body_size_comes_from_the_definition() {
        let p = Physical {
            width_mm: 300.0,
            depth_mm: 250.0,
            height_mm: 400.0,
            ..Physical::default()
        };
        let pose = fixture_pose(&placed(Mount::Hung, 0.0, 0.0, 0.0), Some(&p));
        assert!(near3(pose.body_m, [0.3, 0.25, 0.4]));
        let none = fixture_pose(&placed(Mount::Hung, 0.0, 0.0, 0.0), None);
        assert_eq!(none.body_m, [0.0; 3]);
    }

    #[test]
    fn a_line_spreads_the_points_evenly_with_both_ends_included() {
        let l = layout_line(3, [0.0, 2.0, 6.0], [4.0, 2.0, 6.0]);
        assert_eq!(l, vec![[0.0, 2.0, 6.0], [2.0, 2.0, 6.0], [4.0, 2.0, 6.0]]);
        assert_eq!(layout_line(1, [1.0, 1.0, 1.0], [9.0, 9.0, 9.0]).len(), 1);
        assert_eq!(
            layout_line(1, [1.0, 1.0, 1.0], [9.0, 9.0, 9.0])[0],
            [1.0, 1.0, 1.0]
        );
        assert!(layout_line(0, [0.0; 3], [1.0; 3]).is_empty());
    }

    #[test]
    fn angles_are_given_back_for_ordinary_poses() {
        let m = angles_to_matrix(30.0, 20.0, -10.0);
        let a = matrix_to_angles(&m, [0.0, 0.0, 0.0]);
        assert!(near3(a, [30.0, 20.0, -10.0]), "{a:?}");
    }

    #[test]
    fn at_the_gimbal_lock_the_roll_is_kept_and_nothing_jumps() {
        let m = angles_to_matrix(40.0, 90.0, 25.0);
        let a = matrix_to_angles(&m, [10.0, 85.0, 25.0]);
        assert!(near(a[1], 90.0) && near(a[2], 25.0), "{a:?}");
        let back = angles_to_matrix(a[0], a[1], a[2]);
        for (x, y) in m.iter().zip(&back) {
            assert!(near3(*x, *y));
        }
    }

    #[test]
    fn the_writing_closest_to_the_previous_angles_wins() {
        let m = angles_to_matrix(170.0, 20.0, 170.0);
        let a = matrix_to_angles(&m, [175.0, 25.0, 175.0]);
        assert!(near3(a, [170.0, 20.0, 170.0]), "{a:?}");
        // From the other side the other writing is closer.
        let m = angles_to_matrix(10.0, 170.0, 10.0);
        let a = matrix_to_angles(&m, [10.0, 170.0, 10.0]);
        assert!(near3(a, [10.0, 170.0, 10.0]), "{a:?}");
    }

    proptest! {
        #[test]
        fn angles_survive_a_round_trip_through_the_matrix(
            yaw in -179.0f32..179.0,
            pitch in -80.0f32..80.0,
            roll in -179.0f32..179.0,
        ) {
            let m = angles_to_matrix(yaw, pitch, roll);
            let a = matrix_to_angles(&m, [yaw, pitch, roll]);
            let back = angles_to_matrix(a[0], a[1], a[2]);
            for (x, y) in m.iter().zip(&back) {
                prop_assert!(near3(*x, *y), "{m:?} {back:?}");
            }
            prop_assert!(near3(a, [yaw, pitch, roll]), "{a:?}");
        }

        #[test]
        fn a_matrix_from_angles_is_a_rotation(
            yaw in -360.0f32..360.0,
            pitch in -360.0f32..360.0,
            roll in -360.0f32..360.0,
        ) {
            let m = angles_to_matrix(yaw, pitch, roll);
            let v = apply(&m, [0.3, -0.5, 0.8]);
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            prop_assert!((len - (0.09f32 + 0.25 + 0.64).sqrt()).abs() < 1e-3);
            let t = mul(&m, &[[m[0][0], m[1][0], m[2][0]], [m[0][1], m[1][1], m[2][1]], [m[0][2], m[1][2], m[2][2]]]);
            for (row, id) in t.iter().zip(&IDENTITY) {
                prop_assert!(near3(*row, *id));
            }
        }
    }

    #[test]
    fn the_head_frame_points_its_z_axis_along_the_beam() {
        use crate::beam::beam_in_space;
        use crate::decode::HeadLook;
        for mount in [Mount::Hung, Mount::Standing] {
            let p = StagePlacement {
                fixture: klight_model::FixtureId(1),
                x_m: 1.0,
                y_m: 2.0,
                height_m: 5.0,
                rotation_deg: 30.0,
                mount,
                pitch_deg: 10.0,
                roll_deg: -20.0,
            };
            let pose = fixture_pose(&p, None);
            for (pan, tilt) in [(0.0, 0.0), (40.0, 60.0), (-120.0, -35.0), (200.0, 100.0)] {
                let (yoke, head) = head_frames(&pose, pan, tilt);
                let look = HeadLook {
                    pan_deg: Some(pan),
                    tilt_deg: Some(tilt),
                    ..HeadLook::default()
                };
                let dir = beam_in_space(&p, &look).unwrap().direction;
                let z = [head[0][2], head[1][2], head[2][2]];
                assert!(
                    (0..3).all(|k| (z[k] - dir[k]).abs() < 1e-4),
                    "{z:?} {dir:?}"
                );
                // The yoke does not tilt: its z axis is the pan axis.
                let pan_axis = [
                    pose.rotation[0][2],
                    pose.rotation[1][2],
                    pose.rotation[2][2],
                ];
                let yz = [yoke[0][2], yoke[1][2], yoke[2][2]];
                assert!((0..3).all(|k| (yz[k] - pan_axis[k]).abs() < 1e-4));
            }
        }
    }

    #[test]
    fn the_lens_is_at_the_end_of_the_head_along_the_beam() {
        let p = StagePlacement {
            fixture: klight_model::FixtureId(1),
            x_m: 0.0,
            y_m: 0.0,
            height_m: 5.0,
            rotation_deg: 0.0,
            mount: Mount::Hung,
            pitch_deg: 0.0,
            roll_deg: 0.0,
        };
        let pose = fixture_pose(&p, None);
        // Hung, tilt 0: straight down, from the tilt axis and then the lens.
        let (yoke, head) = head_frames(&pose, 0.0, 0.0);
        let o = lens_offset(&yoke, &head, 1.0);
        assert!(o[0].abs() < 1e-5 && o[1].abs() < 1e-5);
        assert!((o[2] + (HEAD_PIVOT_M + HEAD_LENS_M)).abs() < 1e-5, "{o:?}");
        // Tilt 90°: the lens is level with the tilt axis, away from the pan axis.
        let (yoke, head) = head_frames(&pose, 0.0, 90.0);
        let o = lens_offset(&yoke, &head, 2.0);
        assert!((o[2] + HEAD_PIVOT_M * 2.0).abs() < 1e-4, "{o:?}");
        assert!((o[1] - HEAD_LENS_M * 2.0).abs() < 1e-4, "{o:?}");
        assert_eq!(model_scale(0.0), 1.0);
        assert_eq!(model_scale(10.0), 2.5);
        assert!((model_scale(0.45) - 1.0).abs() < 1e-6);
    }
}
