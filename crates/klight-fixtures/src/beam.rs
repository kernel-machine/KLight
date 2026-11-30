//! Where the beam of a moving head falls on the stage plan (SPEC §7.8).
//!
//! A pure function of the placement and of the decoded look, with no scene
//! graph: the 2D panel draws a cone from it, and a future 3D view can reuse
//! the angles. On the plan `x` grows to the right and `y` towards the
//! audience, so a direction of 0° points at the audience and angles grow
//! clockwise seen from above.

use klight_model::{Mount, StagePlacement};

use crate::decode::HeadLook;

/// Reach of a beam lying level, in metres (drawing length, not a throw
/// distance: the plan has no geometry to hit).
pub const BEAM_LENGTH_M: f32 = 8.0;
/// Full beam angle drawn for a head with no zoom channel.
pub const DEFAULT_BEAM_DEG: f32 = 25.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeamShape {
    /// Direction on the plan, in `0..360`, clockwise from "towards the audience".
    pub dir_deg: f32,
    /// Length of the beam as it is seen from above: 0 when it points straight
    /// down or up.
    pub length_m: f32,
    /// Half of the cone angle, `1..=80`.
    pub half_angle_deg: f32,
    /// Angle below the horizontal, `-90..=90`: positive points at the floor,
    /// ±90 is straight down or up (the plan then shows a pool, not a cone).
    pub elevation_deg: f32,
    /// Radius of the pool of light drawn around the head, in metres. It is 0
    /// for a beam lying level and grows smoothly to its full size as the beam
    /// turns to the vertical, where the cone has no length left.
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

/// The beam of a head seen from above, or `None` when nothing is drawn: the
/// head is dark, its shutter is closed, or it cannot move (no pan and no
/// tilt: a par is drawn by its glyph alone).
///
/// Pan is added to the placement's rotation. Tilt 0 is level; for a `Hung`
/// head a positive tilt points down and for a `Standing` one it points up. A
/// tilt past the vertical turns the beam over: it points the other way.
pub fn beam_on_plan(placement: &StagePlacement, look: &HeadLook) -> Option<BeamShape> {
    if !look.shutter_open || look.intensity <= 0.0 {
        return None;
    }
    if look.pan_deg.is_none() && look.tilt_deg.is_none() {
        return None;
    }
    let pan = look.pan_deg.unwrap_or(0.0);
    let tilt = look.tilt_deg.unwrap_or(0.0);
    if !pan.is_finite() || !tilt.is_finite() || !placement.rotation_deg.is_finite() {
        return None;
    }
    let mut elevation = match placement.mount {
        Mount::Hung => tilt,
        Mount::Standing => -tilt,
    };
    // Into -180..180, then folded: past the vertical the beam turns over.
    elevation = (elevation + 180.0).rem_euclid(360.0) - 180.0;
    let mut dir = placement.rotation_deg + pan;
    if elevation > 90.0 {
        elevation = 180.0 - elevation;
        dir += 180.0;
    } else if elevation < -90.0 {
        elevation = -180.0 - elevation;
        dir += 180.0;
    }
    let half = look
        .beam_deg
        .filter(|b| b.is_finite())
        .unwrap_or(DEFAULT_BEAM_DEG)
        / 2.0;
    let half = half.clamp(1.0, 80.0);
    // A beam pointing down makes a pool as wide as its cone at the height of
    // the head (at least 1 m high, so a standing head still makes a pool).
    let full = (placement.height_m.max(1.0) * half.to_radians().tan()).clamp(0.3, 3.0);
    Some(BeamShape {
        dir_deg: wrap360(dir),
        length_m: BEAM_LENGTH_M * elevation.to_radians().cos().max(0.0),
        half_angle_deg: half,
        elevation_deg: elevation,
        pool_m: full * elevation.to_radians().sin().abs(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use klight_model::FixtureId;

    fn placed(rotation_deg: f32, mount: Mount) -> StagePlacement {
        StagePlacement {
            fixture: FixtureId(1),
            x_m: 0.0,
            y_m: 0.0,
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

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn the_pool_grows_smoothly_as_the_beam_turns_vertical() {
        let p = placed(0.0, Mount::Hung);
        let at = |tilt: f32| beam_on_plan(&p, &look(0.0, tilt)).map(|b| b.pool_m);
        let (level, mid, near, down) = (at(0.0), at(45.0), at(80.0), at(90.0));
        assert!(level.is_some_and(|r| r.abs() < 1e-4));
        let (mid, near, down) = (
            mid.unwrap_or(-1.0),
            near.unwrap_or(-1.0),
            down.unwrap_or(-1.0),
        );
        assert!(
            0.0 < mid && mid < near && near < down,
            "{mid} {near} {down}"
        );
        // Past the vertical it falls again: the beam turns over.
        let over = at(100.0).unwrap_or(-1.0);
        assert!(over < down && over > 0.0, "{over}");
    }

    #[test]
    fn pan_turns_the_beam_from_the_rotation_of_the_fixture() {
        let b = beam_on_plan(&placed(0.0, Mount::Hung), &look(0.0, 0.0)).unwrap();
        assert!(near(b.dir_deg, 0.0) && near(b.length_m, BEAM_LENGTH_M));
        let b = beam_on_plan(&placed(90.0, Mount::Hung), &look(-135.0, 0.0)).unwrap();
        assert!(near(b.dir_deg, 315.0), "{b:?}");
    }

    #[test]
    fn tilt_foreshortens_the_beam_to_a_pool_straight_down() {
        let level = beam_on_plan(&placed(0.0, Mount::Hung), &look(0.0, 0.0)).unwrap();
        let down = beam_on_plan(&placed(0.0, Mount::Hung), &look(0.0, 90.0)).unwrap();
        let half = beam_on_plan(&placed(0.0, Mount::Hung), &look(0.0, 60.0)).unwrap();
        assert!(near(down.length_m, 0.0) && near(down.elevation_deg, 90.0));
        assert!(near(half.length_m, level.length_m * 0.5), "{half:?}");
    }

    #[test]
    fn past_the_vertical_the_beam_points_the_other_way() {
        let b = beam_on_plan(&placed(0.0, Mount::Hung), &look(0.0, 120.0)).unwrap();
        assert!(
            near(b.dir_deg, 180.0) && near(b.elevation_deg, 60.0),
            "{b:?}"
        );
        let b = beam_on_plan(&placed(0.0, Mount::Hung), &look(0.0, -120.0)).unwrap();
        assert!(
            near(b.dir_deg, 180.0) && near(b.elevation_deg, -60.0),
            "{b:?}"
        );
    }

    #[test]
    fn a_standing_head_tilts_up_where_a_hung_one_tilts_down() {
        let hung = beam_on_plan(&placed(0.0, Mount::Hung), &look(0.0, 30.0)).unwrap();
        let stand = beam_on_plan(&placed(0.0, Mount::Standing), &look(0.0, 30.0)).unwrap();
        assert!(near(hung.elevation_deg, 30.0) && near(stand.elevation_deg, -30.0));
        assert!(near(hung.length_m, stand.length_m));
    }

    #[test]
    fn the_cone_follows_the_zoom_and_stays_in_range() {
        let mut l = look(0.0, 0.0);
        assert!(near(
            beam_on_plan(&placed(0.0, Mount::Hung), &l)
                .unwrap()
                .half_angle_deg,
            DEFAULT_BEAM_DEG / 2.0
        ));
        l.beam_deg = Some(10.0);
        assert!(near(
            beam_on_plan(&placed(0.0, Mount::Hung), &l)
                .unwrap()
                .half_angle_deg,
            5.0
        ));
        l.beam_deg = Some(0.0);
        assert!(near(
            beam_on_plan(&placed(0.0, Mount::Hung), &l)
                .unwrap()
                .half_angle_deg,
            1.0
        ));
        l.beam_deg = Some(400.0);
        assert!(near(
            beam_on_plan(&placed(0.0, Mount::Hung), &l)
                .unwrap()
                .half_angle_deg,
            80.0
        ));
    }

    #[test]
    fn nothing_is_drawn_for_a_dark_closed_or_fixed_head() {
        let p = placed(0.0, Mount::Hung);
        let mut dark = look(0.0, 0.0);
        dark.intensity = 0.0;
        assert!(beam_on_plan(&p, &dark).is_none());
        let mut closed = look(0.0, 0.0);
        closed.shutter_open = false;
        assert!(beam_on_plan(&p, &closed).is_none());
        assert!(beam_on_plan(&p, &HeadLook::default()).is_none());
        assert!(beam_on_plan(&p, &look(f32::NAN, 0.0)).is_none());
    }

    #[test]
    fn a_head_with_only_pan_or_only_tilt_still_has_a_beam() {
        let l = HeadLook {
            pan_deg: Some(10.0),
            ..HeadLook::default()
        };
        assert!(beam_on_plan(&placed(0.0, Mount::Hung), &l).is_some());
    }
}
