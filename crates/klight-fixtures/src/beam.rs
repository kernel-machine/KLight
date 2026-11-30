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
    /// Radius of the pool of light around the head, in metres: the width of
    /// the cone at a throw as long as the head is high, as much as the beam
    /// is vertical. 0 for a beam lying level; the floor spot of a beam
    /// pointing straight down.
    pub pool_m: f32,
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
/// Pan is added to the placement's rotation. Tilt 0 is level; for a `Hung`
/// head a positive tilt points down and for a `Standing` one it points up. A
/// tilt past the vertical turns the beam over.
pub fn beam_in_space(placement: &StagePlacement, look: &HeadLook) -> Option<Beam> {
    if !look.shutter_open || look.intensity <= 0.0 {
        return None;
    }
    if look.pan_deg.is_none() && look.tilt_deg.is_none() {
        return None;
    }
    let pan = look.pan_deg.unwrap_or(0.0);
    let tilt = look.tilt_deg.unwrap_or(0.0);
    let p = placement;
    if ![pan, tilt, p.rotation_deg, p.x_m, p.y_m, p.height_m]
        .iter()
        .all(|v| v.is_finite())
    {
        return None;
    }
    let below = match p.mount {
        Mount::Hung => tilt,
        Mount::Standing => -tilt,
    }
    .to_radians();
    let heading = (p.rotation_deg + pan).to_radians();
    let level = below.cos();
    let half = look
        .beam_deg
        .filter(|b| b.is_finite())
        .unwrap_or(DEFAULT_BEAM_DEG)
        / 2.0;
    Some(Beam {
        origin: [p.x_m, p.y_m, p.height_m.max(0.0)],
        direction: [-heading.sin() * level, heading.cos() * level, -below.sin()],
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
            pool_m: self.origin[2] * self.half_angle_deg.to_radians().tan() * dz.abs(),
        }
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

    #[test]
    fn a_hung_head_tilted_down_points_at_the_floor_from_its_height() {
        let b = beam_in_space(&placed(0.0, Mount::Hung), &look(0.0, 90.0)).unwrap();
        assert_eq!(b.origin, [2.0, 3.0, 5.0]);
        let [x, y, z] = b.direction;
        assert!(near(x, 0.0) && near(y, 0.0) && near(z, -1.0), "{b:?}");
        // Straight down, the pool is the spot on the floor.
        let spot = 5.0 * (DEFAULT_BEAM_DEG / 2.0).to_radians().tan();
        assert!(near(b.on_plan().pool_m, spot), "{b:?}");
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
    fn the_pool_grows_smoothly_as_the_beam_turns_vertical() {
        let p = placed(0.0, Mount::Hung);
        let at = |tilt: f32| plan(&p, &look(0.0, tilt)).map_or(-1.0, |b| b.pool_m);
        let (level, mid, near, down) = (at(0.0), at(45.0), at(80.0), at(90.0));
        assert!(level.abs() < 1e-4, "{level}");
        assert!(
            0.0 < mid && mid < near && near < down,
            "{mid} {near} {down}"
        );
        // Past the vertical it falls again: the beam turns over.
        let over = at(100.0);
        assert!(over < down && over > 0.0, "{over}");
    }

    #[test]
    fn pan_turns_the_beam_from_the_rotation_of_the_fixture() {
        let b = plan(&placed(0.0, Mount::Hung), &look(0.0, 0.0)).unwrap();
        assert!(near(b.dir_deg, 0.0) && near(b.reach, 1.0), "{b:?}");
        let b = plan(&placed(90.0, Mount::Hung), &look(-135.0, 0.0)).unwrap();
        assert!(near(b.dir_deg, 315.0), "{b:?}");
    }

    #[test]
    fn tilt_foreshortens_the_beam_seen_from_above() {
        let down = plan(&placed(0.0, Mount::Hung), &look(0.0, 90.0)).unwrap();
        let half = plan(&placed(0.0, Mount::Hung), &look(0.0, 60.0)).unwrap();
        assert!(near(down.reach, 0.0) && near(down.elevation_deg, 90.0));
        assert!(near(half.reach, 0.5), "{half:?}");
    }

    #[test]
    fn past_the_vertical_the_beam_points_the_other_way() {
        let b = plan(&placed(0.0, Mount::Hung), &look(0.0, 120.0)).unwrap();
        assert!(
            near(b.dir_deg, 180.0) && near(b.elevation_deg, 60.0),
            "{b:?}"
        );
        let b = plan(&placed(0.0, Mount::Hung), &look(0.0, -120.0)).unwrap();
        assert!(
            near(b.dir_deg, 180.0) && near(b.elevation_deg, -60.0),
            "{b:?}"
        );
    }

    #[test]
    fn a_standing_head_tilts_up_where_a_hung_one_tilts_down() {
        let hung = plan(&placed(0.0, Mount::Hung), &look(0.0, 30.0)).unwrap();
        let stand = plan(&placed(0.0, Mount::Standing), &look(0.0, 30.0)).unwrap();
        assert!(near(hung.elevation_deg, 30.0) && near(stand.elevation_deg, -30.0));
        assert!(near(hung.reach, stand.reach));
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
    fn a_head_with_only_pan_or_only_tilt_still_has_a_beam() {
        let l = HeadLook {
            pan_deg: Some(10.0),
            ..HeadLook::default()
        };
        assert!(beam_in_space(&placed(0.0, Mount::Hung), &l).is_some());
    }
}
