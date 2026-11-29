//! Movements written on an area of the room: each head converts the shape
//! with its own calibration, the live focus moves and narrows the area, and
//! the calibration is made by aiming the lights at its edges.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::compile::CompiledShow;
use klight_engine_core::effects::{
    area_to_degrees, degrees_to_area, movement_in_degrees, movement_on_area, switch_movement_area,
    Focus,
};
use klight_engine_core::preview::movement_reach;
use klight_engine_core::Engine;
use klight_fixtures::convert::dmx16_to_degrees;
use klight_model::function::{Direction, MovementShape, RunMode};
use klight_model::vc::{WidgetKind, WidgetProps};
use klight_model::*;
use proptest::prelude::*;

const ROOM: AreaId = AreaId(1);
const FX: FunctionId = FunctionId(70);
const SPOT1_ONLY: GroupId = GroupId(9);
const MS: u64 = 1000;
/// Spot 1: pan at 40 (fine 41), tilt at 42 (fine 43), 540° and 270° of range.
const PAN1: usize = 40;
const TILT1: usize = 42;
/// Spot 2 has its pan inverted.
const PAN2: usize = 60;
const TILT2: usize = 62;

const CAL1: AreaCalibration = AreaCalibration {
    center_pan: 10.0,
    center_tilt: -20.0,
    half_pan: 30.0,
    half_tilt: 15.0,
};
const CAL2: AreaCalibration = AreaCalibration {
    center_pan: -40.0,
    center_tilt: 0.0,
    half_pan: 20.0,
    half_tilt: 20.0,
};

fn show() -> Show {
    let mut s = test_show();
    s.areas.push(Area {
        id: ROOM,
        name: "Room".into(),
    });
    s.groups.push(FixtureGroup {
        id: SPOT1_ONLY,
        name: "Spot 1".into(),
        members: vec![GroupMember {
            fixture: SPOT1,
            head: 0,
            grid: None,
        }],
        grid_width: 0,
        grid_height: 0,
    });
    for (id, calibration) in [(SPOT1, CAL1), (SPOT2, CAL2)] {
        if let Some(f) = s.fixtures.iter_mut().find(|f| f.id == id) {
            f.areas.push(FixtureArea {
                area: ROOM,
                calibration,
            });
        }
    }
    s
}

/// A circle that fills the area, one cycle a second.
fn on_room(group: GroupId) -> MovementEffect {
    MovementEffect {
        group,
        shape: MovementShape::Circle,
        center_pan: 0.0,
        center_tilt: 0.0,
        width: 1.0,
        height: 1.0,
        period: TimeValue::Ms(1000),
        phase_spread: 0.0,
        direction: Direction::Forward,
        rotation: 0.0,
        mirror: MovementMirror::None,
        run_mode: RunMode::Loop,
        relative: false,
        area: Some(ROOM),
        fade_in: TimeValue::ZERO,
        fade_out: TimeValue::ZERO,
    }
}

fn function(m: MovementEffect) -> Function {
    Function {
        id: FX,
        folder: None,
        name: "On the room".into(),
        kind: FunctionKind::MovementEffect(m),
    }
}

fn started(s: Show, m: MovementEffect) -> Engine {
    let mut e = engine(s);
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: function(m),
        },
    );
    ok(&mut e, 0, Command::StartFunction { id: FX });
    e
}

/// Pan and tilt, in degrees of the channels, at a pan address (+2 for tilt).
fn channels_at(e: &Engine, pan: usize, tilt: usize) -> (f32, f32) {
    let v = |a: usize| u16::from(dmx(e, a)) << 8 | u16::from(dmx(e, a + 1));
    (
        dmx16_to_degrees(v(pan), 540.0),
        dmx16_to_degrees(v(tilt), 270.0),
    )
}

/// Where Spot 1 points, in degrees of the show.
fn spot1(e: &Engine) -> (f32, f32) {
    channels_at(e, PAN1, TILT1)
}

/// Where Spot 2 points, in degrees of the show (its pan is inverted).
fn spot2(e: &Engine) -> (f32, f32) {
    let (p, t) = channels_at(e, PAN2, TILT2);
    (-p, t)
}

fn near(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05
}

fn focus_of(e: &Engine) -> AreaFocus {
    e.runtime_state().area_focus[0]
}

fn set_focus(e: &mut Engine, now: u64, x: f32, y: f32, zoom: f32, glide: TimeValue) {
    ok(
        e,
        now,
        Command::SetAreaFocus {
            area: ROOM,
            x,
            y,
            zoom,
            glide,
        },
    );
}

#[test]
fn a_head_follows_the_shape_through_its_own_calibration() {
    let mut e = started(show(), on_room(SPOT1_ONLY));
    // The circle starts at the right edge of the area, at its middle height.
    e.tick(0);
    assert!(near(spot1(&e), (40.0, -20.0)), "{:?}", spot1(&e));
    // A quarter on it is at the top, in the middle.
    e.tick(250 * MS);
    assert!(near(spot1(&e), (10.0, -5.0)), "{:?}", spot1(&e));
    e.tick(500 * MS);
    assert!(near(spot1(&e), (-20.0, -20.0)), "{:?}", spot1(&e));
}

#[test]
fn two_heads_calibrated_differently_each_cover_their_own_area() {
    let mut e = started(show(), on_room(G_SPOTS));
    e.tick(0);
    // The same point of the area (the right edge), at two places in the room.
    assert!(near(spot1(&e), (40.0, -20.0)), "{:?}", spot1(&e));
    assert!(near(spot2(&e), (-20.0, 0.0)), "{:?}", spot2(&e));
    e.tick(250 * MS);
    assert!(near(spot1(&e), (10.0, -5.0)), "{:?}", spot1(&e));
    assert!(near(spot2(&e), (-40.0, 20.0)), "{:?}", spot2(&e));
}

#[test]
fn the_focus_moves_and_narrows_the_area() {
    let mut e = started(show(), on_room(SPOT1_ONLY));
    set_focus(&mut e, 0, 0.5, 0.0, 0.5, TimeValue::ZERO);
    // The right edge of the circle is the right edge of the area again.
    e.tick(0);
    assert!(near(spot1(&e), (40.0, -20.0)), "{:?}", spot1(&e));
    // A quarter on, the top of the circle is half way up, in the middle of
    // the right half.
    e.tick(250 * MS);
    assert!(near(spot1(&e), (25.0, -12.5)), "{:?}", spot1(&e));
    // Back to the whole area.
    ok(
        &mut e,
        250 * MS,
        Command::ResetAreaFocus {
            area: ROOM,
            glide: TimeValue::ZERO,
        },
    );
    e.tick(250 * MS);
    assert!(near(spot1(&e), (10.0, -5.0)), "{:?}", spot1(&e));
}

#[test]
fn a_focus_stays_inside_its_area() {
    let mut e = engine(show());
    set_focus(&mut e, 0, 0.9, -0.9, 0.5, TimeValue::ZERO);
    let f = focus_of(&e);
    assert_eq!((f.x, f.y, f.zoom), (0.5, -0.5, 0.5));
    set_focus(&mut e, 0, 0.0, 0.0, 0.0, TimeValue::ZERO);
    assert!((focus_of(&e).zoom - MIN_FOCUS_ZOOM).abs() < 1e-6);
    set_focus(&mut e, 0, 0.0, 0.0, 7.0, TimeValue::ZERO);
    assert_eq!(focus_of(&e).zoom, 1.0);
    for bad in [f32::NAN, f32::INFINITY] {
        let r = err(
            &mut e,
            0,
            Command::SetAreaFocus {
                area: ROOM,
                x: bad,
                y: 0.0,
                zoom: 1.0,
                glide: TimeValue::ZERO,
            },
        );
        assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
    }
    let r = err(
        &mut e,
        0,
        Command::SetAreaFocus {
            area: AreaId(99),
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
            glide: TimeValue::ZERO,
        },
    );
    assert!(matches!(r, CommandError::NotFound { .. }), "{r:?}");
}

#[test]
fn the_focus_glides_to_its_target() {
    let mut e = engine(show());
    set_focus(&mut e, 0, 0.5, 0.0, 0.5, TimeValue::Ms(1000));
    // The target is known at once, the focus is still on the whole area.
    let f = focus_of(&e);
    assert_eq!((f.target_x, f.target_zoom), (0.5, 0.5));
    assert_eq!((f.x, f.zoom), (0.0, 1.0));
    e.tick(500 * MS);
    let f = focus_of(&e);
    assert!(
        (f.x - 0.25).abs() < 1e-3 && (f.zoom - 0.75).abs() < 1e-3,
        "{f:?}"
    );
    // A new target half way starts from where the focus is, not from the end.
    set_focus(&mut e, 500 * MS, -0.25, 0.0, 0.75, TimeValue::Ms(1000));
    e.tick(1000 * MS);
    let f = focus_of(&e);
    assert!(
        (f.x - 0.0).abs() < 1e-3 && (f.zoom - 0.75).abs() < 1e-3,
        "{f:?}"
    );
    e.tick(1500 * MS);
    let f = focus_of(&e);
    assert_eq!((f.x, f.zoom), (-0.25, 0.75));
}

#[test]
fn a_glide_in_beats_follows_the_tempo() {
    let mut e = engine(show());
    // 120 BPM: a beat lasts 500 ms.
    set_focus(&mut e, 0, 0.5, 0.0, 0.5, TimeValue::Beats(1.0));
    e.tick(250 * MS);
    let f = focus_of(&e);
    assert!((f.x - 0.25).abs() < 1e-3, "{f:?}");
    e.tick(500 * MS);
    assert_eq!(focus_of(&e).x, 0.5);
}

#[test]
fn a_fan_opens_over_the_area_and_the_focus() {
    let mut m = on_room(G_SPOTS);
    m.shape = MovementShape::Fan { hold: 0 };
    m.width = 1.0;
    let excursion = |zoom: f32| {
        let mut e = started(show(), m.clone());
        set_focus(&mut e, 0, 0.0, 0.0, zoom, TimeValue::ZERO);
        let (mut far1, mut far2) = (0.0f32, 0.0f32);
        for k in 0..=20 {
            e.tick(k * 50 * MS);
            far1 = far1.max((spot1(&e).0 - CAL1.center_pan).abs());
            far2 = far2.max((spot2(&e).0 - CAL2.center_pan).abs());
        }
        (far1, far2)
    };
    let (a1, a2) = excursion(1.0);
    // The outer heads open as far as the area is wide, each in its own degrees.
    assert!((a1 - CAL1.half_pan).abs() < 0.5, "{a1}");
    assert!((a2 - CAL2.half_pan).abs() < 0.5, "{a2}");
    let (b1, b2) = excursion(0.5);
    assert!((b1 - CAL1.half_pan / 2.0).abs() < 0.5, "{b1}");
    assert!((b2 - CAL2.half_pan / 2.0).abs() < 0.5, "{b2}");
}

#[test]
fn a_head_without_a_calibration_does_not_follow() {
    let mut s = show();
    s.fixtures
        .iter_mut()
        .filter(|f| f.id == SPOT2)
        .for_each(|f| f.areas.clear());
    let mut e = started(s, on_room(G_SPOTS));
    e.tick(0);
    let idle = spot2(&e);
    e.tick(250 * MS);
    assert_eq!(spot2(&e), idle);
    // The other head does.
    assert!(near(spot1(&e), (10.0, -5.0)), "{:?}", spot1(&e));
    // It is listed, and the reach says which head.
    let warnings = e.snapshot().warnings;
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("Spot 2") && w.contains("not calibrated")),
        "{warnings:?}"
    );
    let show = e.show().clone();
    let reach = movement_reach(
        &show,
        &CompiledShow::build(&show),
        &on_room(G_SPOTS),
        Focus::WHOLE,
    );
    let calibrated: Vec<bool> = reach.heads.iter().map(|h| h.calibrated).collect();
    assert_eq!(calibrated, vec![true, false]);
}

#[test]
fn a_movement_on_an_area_is_checked() {
    let mut e = engine(show());
    let mut relative = on_room(G_SPOTS);
    relative.relative = true;
    let r = err(
        &mut e,
        0,
        Command::SetFunction {
            function: function(relative),
        },
    );
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
    let mut unknown = on_room(G_SPOTS);
    unknown.area = Some(AreaId(42));
    let r = err(
        &mut e,
        0,
        Command::SetFunction {
            function: function(unknown),
        },
    );
    assert!(matches!(r, CommandError::NotFound { .. }), "{r:?}");
}

#[test]
fn calibrations_are_checked() {
    let mut e = engine(show());
    for bad in [
        AreaCalibration {
            half_pan: 0.0,
            ..CAL1
        },
        AreaCalibration {
            half_tilt: 0.05,
            ..CAL1
        },
        AreaCalibration {
            half_pan: -0.05,
            ..CAL1
        },
        AreaCalibration {
            center_pan: f32::NAN,
            ..CAL1
        },
    ] {
        let r = err(
            &mut e,
            0,
            Command::SetAreaCalibration {
                fixture: SPOT1,
                area: ROOM,
                calibration: Some(bad),
            },
        );
        assert!(
            matches!(
                r,
                CommandError::Patch {
                    error: validate::PatchError::InvalidAreaCalibration
                }
            ),
            "{r:?}"
        );
    }
    // A negative half width is a valid area turned the other way.
    ok(
        &mut e,
        0,
        Command::SetAreaCalibration {
            fixture: SPOT1,
            area: ROOM,
            calibration: Some(AreaCalibration {
                half_pan: -30.0,
                ..CAL1
            }),
        },
    );
    let r = err(
        &mut e,
        0,
        Command::SetAreaCalibration {
            fixture: SPOT1,
            area: AreaId(5),
            calibration: Some(CAL1),
        },
    );
    assert!(matches!(r, CommandError::NotFound { .. }), "{r:?}");
    // Patching a fixture with a calibration for a missing area, or two for
    // the same one, is refused.
    let mut f = e.show().fixture(SPOT1).unwrap().clone();
    f.areas.push(FixtureArea {
        area: ROOM,
        calibration: CAL1,
    });
    let r = err(
        &mut e,
        0,
        Command::PatchFixture {
            fixture: f.clone(),
            force: true,
        },
    );
    assert!(
        matches!(
            r,
            CommandError::Patch {
                error: validate::PatchError::DuplicateAreaCalibration { .. }
            }
        ),
        "{r:?}"
    );
    f.areas = vec![FixtureArea {
        area: AreaId(8),
        calibration: CAL1,
    }];
    let r = err(
        &mut e,
        0,
        Command::PatchFixture {
            fixture: f,
            force: true,
        },
    );
    assert!(
        matches!(
            r,
            CommandError::Patch {
                error: validate::PatchError::UnknownArea { .. }
            }
        ),
        "{r:?}"
    );
}

#[test]
fn an_area_in_use_is_not_deleted_and_an_unused_one_takes_its_calibrations() {
    let mut e = engine(show());
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: function(on_room(G_SPOTS)),
        },
    );
    let r = err(&mut e, 0, Command::DeleteArea { area: ROOM });
    match r {
        CommandError::InvalidValue { reason } => {
            assert!(reason.contains("On the room"), "{reason}")
        }
        other => panic!("{other:?}"),
    }
    assert!(e.show().area(ROOM).is_some());
    ok(&mut e, 0, Command::RemoveFunction { id: FX });
    ok(&mut e, 0, Command::DeleteArea { area: ROOM });
    assert!(e.show().areas.is_empty());
    assert!(e.show().fixtures.iter().all(|f| f.areas.is_empty()));
    // Undo brings both back.
    ok(&mut e, 0, Command::Undo);
    assert!(e.show().area(ROOM).is_some());
    assert!(e.show().fixture(SPOT1).unwrap().area(ROOM).is_some());
}

#[test]
fn areas_are_added_renamed_and_calibrated() {
    let mut e = engine(Show::default());
    ok(
        &mut e,
        0,
        Command::AddArea {
            name: " Bar ".into(),
        },
    );
    ok(
        &mut e,
        0,
        Command::AddArea {
            name: "Stage".into(),
        },
    );
    let areas = e.show().areas.clone();
    assert_eq!(
        areas.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
        ["Bar", "Stage"]
    );
    assert_ne!(areas[0].id, areas[1].id);
    ok(
        &mut e,
        0,
        Command::RenameArea {
            area: areas[1].id,
            name: "Main stage".into(),
        },
    );
    assert_eq!(e.show().area(areas[1].id).unwrap().name, "Main stage");
    let r = err(&mut e, 0, Command::AddArea { name: "  ".into() });
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
}

#[test]
fn structure_is_locked_in_show_mode_but_the_focus_is_not() {
    let mut e = engine(show());
    ok(
        &mut e,
        0,
        Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        },
    );
    let r = err(&mut e, 0, Command::AddArea { name: "Bar".into() });
    assert!(matches!(r, CommandError::ShowModeLocked), "{r:?}");
    set_focus(&mut e, 0, 0.25, 0.0, 0.5, TimeValue::ZERO);
    assert_eq!(focus_of(&e).x, 0.25);
}

#[test]
fn an_operator_holds_the_focus_against_automation() {
    let mut e = engine(show());
    set_focus(&mut e, 0, 0.25, 0.0, 0.5, TimeValue::ZERO);
    let automation = CommandEnvelope {
        id: 1,
        source: CommandSource::Automation {
            name: "auto".into(),
        },
        command: Command::ResetAreaFocus {
            area: ROOM,
            glide: TimeValue::ZERO,
        },
    };
    let r = e.apply(1, automation.clone()).result;
    assert!(matches!(r, Err(CommandError::Overridden)), "{r:?}");
    assert_eq!(focus_of(&e).zoom, 0.5);
    // Once the operator lets go, automation drives it again.
    ok(
        &mut e,
        2,
        Command::ReleaseControl {
            control: ControlKey::AreaFocus(ROOM),
        },
    );
    assert!(e.apply(3, automation).result.is_ok());
    assert_eq!(focus_of(&e).zoom, 1.0);
}

#[test]
fn the_focus_survives_an_edit_but_not_the_loss_of_its_area() {
    let mut e = engine(show());
    set_focus(&mut e, 0, 0.25, 0.0, 0.5, TimeValue::ZERO);
    ok(
        &mut e,
        0,
        Command::SetShowName {
            name: "again".into(),
        },
    );
    assert_eq!(focus_of(&e).zoom, 0.5);
    ok(&mut e, 0, Command::AddArea { name: "Bar".into() });
    let state = e.runtime_state();
    assert_eq!(state.area_focus.len(), 2);
    assert_eq!(state.area_focus[0].zoom, 0.5);
    assert_eq!(state.area_focus[1].zoom, 1.0);
}

/// Aims Spot 1 and Spot 2 with the raw channels of the Simple Desk and lets
/// the engine output them.
fn aim(e: &mut Engine, now: u64, spot1: (u8, u8), spot2: (u8, u8)) {
    for (pan, tilt, (p, t)) in [(PAN1, TILT1, spot1), (PAN2, TILT2, spot2)] {
        for (address, value) in [(pan, p), (pan + 1, 0), (tilt, t), (tilt + 1, 0)] {
            ok(
                e,
                now,
                Command::SetChannel {
                    universe: U1,
                    address: u16::try_from(address).unwrap(),
                    value: Some(value),
                },
            );
        }
    }
    e.tick(now);
}

#[test]
fn calibrating_by_pointing_at_the_edges() {
    let mut s = test_show();
    s.areas.push(Area {
        id: ROOM,
        name: "Room".into(),
    });
    let mut e = engine(s);
    let deg = |byte: u8, range: f32| dmx16_to_degrees(u16::from(byte) << 8, range);
    let edge = |e: &mut Engine, now, fixtures: Vec<FixtureId>, edge| {
        ok(
            e,
            now,
            Command::CalibrateAreaEdge {
                fixtures,
                area: ROOM,
                edge,
            },
        );
    };
    // Left, then right; bottom, then top.
    aim(&mut e, 0, (100, 90), (100, 90));
    edge(&mut e, 1, vec![SPOT1, SPOT2], AreaEdge::Left);
    aim(&mut e, 2, (140, 130), (140, 130));
    edge(&mut e, 3, vec![SPOT1, SPOT2], AreaEdge::Right);
    edge(&mut e, 4, vec![SPOT1, SPOT2], AreaEdge::Top);
    aim(&mut e, 5, (140, 90), (140, 90));
    edge(&mut e, 6, vec![SPOT1, SPOT2], AreaEdge::Bottom);

    let (l, r) = (deg(100, 540.0), deg(140, 540.0));
    let (b, t) = (deg(90, 270.0), deg(130, 270.0));
    let one = e
        .show()
        .fixture(SPOT1)
        .unwrap()
        .area(ROOM)
        .copied()
        .unwrap();
    assert!((one.center_pan - (l + r) / 2.0).abs() < 1e-3, "{one:?}");
    assert!((one.half_pan - (r - l) / 2.0).abs() < 1e-3, "{one:?}");
    assert!((one.center_tilt - (b + t) / 2.0).abs() < 1e-3, "{one:?}");
    assert!((one.half_tilt - (t - b) / 2.0).abs() < 1e-3, "{one:?}");
    // Spot 2 has its pan inverted: the left edge it was aimed at is seen from
    // the show as the opposite side, and the area ends up in the same degrees
    // of the show, mirrored in its own channels.
    let two = e
        .show()
        .fixture(SPOT2)
        .unwrap()
        .area(ROOM)
        .copied()
        .unwrap();
    assert!((two.center_pan - (-(l + r) / 2.0)).abs() < 1e-3, "{two:?}");
    // Its left is the higher pan: the half width is negative, not mirrored.
    assert!((two.half_pan + (r - l) / 2.0).abs() < 1e-3, "{two:?}");
    assert!((two.center_tilt - one.center_tilt).abs() < 1e-3, "{two:?}");
}

/// A head whose left of the room is at a higher pan than its right: x = -1
/// still goes to the Left edge, the area is not mirrored.
#[test]
fn an_area_keeps_its_direction_when_the_left_edge_is_the_higher_angle() {
    let left = AreaCalibration::with_edge(None, AreaEdge::Left, 30.0, Some(0.0));
    let cal = AreaCalibration::with_edge(Some(left), AreaEdge::Right, -30.0, Some(0.0));
    assert!(cal.is_valid());
    let at_left = area_to_degrees(&cal, (-1.0, 0.0));
    let at_right = area_to_degrees(&cal, (1.0, 0.0));
    assert!((at_left.0 - 30.0).abs() < 1e-3, "{at_left:?}");
    assert!((at_right.0 + 30.0).abs() < 1e-3, "{at_right:?}");
    // The same in the other order, and the way back.
    let right = AreaCalibration::with_edge(None, AreaEdge::Right, -30.0, Some(0.0));
    let again = AreaCalibration::with_edge(Some(right), AreaEdge::Left, 30.0, Some(0.0));
    assert!((area_to_degrees(&again, (-1.0, 0.0)).0 - 30.0).abs() < 1e-3);
    assert!((degrees_to_area(&cal, (30.0, 0.0)).0 + 1.0).abs() < 1e-3);
    // Moving a movement onto the area keeps its sizes positive.
    let m = klight_engine_core::effects::movement_on_area(
        &MovementEffect {
            area: None,
            center_pan: 0.0,
            center_tilt: 0.0,
            width: 30.0,
            height: 30.0,
            ..on_room(SPOT1_ONLY)
        },
        ROOM,
        &cal,
    );
    assert!(m.width > 0.0 && m.height > 0.0, "{m:?}");
}

/// The axis that was not aimed at uses where the head is.
#[test]
fn the_axis_not_aimed_at_yet_starts_where_the_head_is() {
    let c = AreaCalibration::with_edge(None, AreaEdge::Left, 12.0, Some(-25.0));
    assert_eq!(c.center_tilt, -25.0);
    assert_eq!(c.center_pan, 22.0);
    assert_eq!(c.half_pan, 10.0);
}

#[test]
fn calibrating_a_fixture_that_does_not_move_is_refused() {
    let mut s = test_show();
    s.areas.push(Area {
        id: ROOM,
        name: "Room".into(),
    });
    let mut e = engine(s);
    let r = err(
        &mut e,
        0,
        Command::CalibrateAreaEdge {
            fixtures: vec![DIM1],
            area: ROOM,
            edge: AreaEdge::Left,
        },
    );
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
    assert!(e.show().fixture(DIM1).unwrap().areas.is_empty());
}

#[test]
fn the_position_limits_still_have_the_last_word() {
    let mut s = show();
    s.fixtures
        .iter_mut()
        .filter(|f| f.id == SPOT1)
        .for_each(|f| {
            f.position_limits = Some(PositionLimits {
                pan_min: -90.0,
                pan_max: 20.0,
                tilt_min: -90.0,
                tilt_max: 90.0,
            });
        });
    let mut e = started(s, on_room(SPOT1_ONLY));
    // The right edge of the area is at 40°, beyond the limit.
    e.tick(0);
    assert!(spot1(&e).0 <= 20.05, "{:?}", spot1(&e));
    // The editor says so.
    let show = e.show().clone();
    let reach = movement_reach(
        &show,
        &CompiledShow::build(&show),
        &on_room(SPOT1_ONLY),
        Focus::WHOLE,
    );
    assert!(reach.clipped);
    // Narrowing the focus to the left half takes the shape out of the limit.
    let reach = movement_reach(
        &show,
        &CompiledShow::build(&show),
        &on_room(SPOT1_ONLY),
        Focus {
            x: -0.5,
            y: 0.0,
            zoom: 0.5,
        },
    );
    assert!(!reach.clipped);
}

#[test]
fn a_movement_in_degrees_goes_to_an_area_and_back_without_moving() {
    let degrees = MovementEffect {
        area: None,
        center_pan: 25.0,
        center_tilt: -10.0,
        width: 30.0,
        height: 15.0,
        ..on_room(SPOT1_ONLY)
    };
    let on = movement_on_area(&degrees, ROOM, &CAL1);
    assert_eq!(on.area, Some(ROOM));
    assert!((on.center_pan - 0.5).abs() < 1e-6, "{on:?}");
    assert!((on.center_tilt - 10.0 / 15.0).abs() < 1e-6, "{on:?}");
    // The extremes of the shape land on the same degrees.
    assert!((on.width - 0.5).abs() < 1e-6 && (on.height - 0.5).abs() < 1e-6);
    let back = movement_in_degrees(&on, &CAL1);
    assert_eq!(back.area, None);
    assert!((back.center_pan - 25.0).abs() < 1e-4);
    assert!((back.center_tilt + 10.0).abs() < 1e-4);
    assert!((back.width - 30.0).abs() < 1e-4 && (back.height - 15.0).abs() < 1e-4);
    // And the engine puts the head where the degrees did.
    let mut in_degrees = started(show(), degrees.clone());
    let mut on_the_area = started(show(), on);
    for k in 0..8 {
        in_degrees.tick(k * 125 * MS);
        on_the_area.tick(k * 125 * MS);
        assert!(near(spot1(&in_degrees), spot1(&on_the_area)), "{k}");
    }
    let c = degrees_to_area(&CAL1, (CAL1.center_pan, CAL1.center_tilt));
    assert_eq!(c, (0.0, 0.0));
}

proptest! {
    /// Aiming at two opposite edges, in any order, makes a valid area
    /// between them.
    #[test]
    fn two_edges_make_the_area_between_them(a in -270.0f32..270.0, b in -270.0f32..270.0) {
        for (first, second) in [(AreaEdge::Left, AreaEdge::Right), (AreaEdge::Top, AreaEdge::Bottom)] {
            let one = AreaCalibration::with_edge(None, first, a, Some(0.0));
            let both = AreaCalibration::with_edge(Some(one), second, b, Some(0.0));
            let reverse = AreaCalibration::with_edge(Some(AreaCalibration::with_edge(None, second, b, Some(0.0))), first, a, Some(0.0));
            prop_assert!(both.is_valid() && reverse.is_valid());
            let (centre, half, c2, h2) = match first {
                AreaEdge::Left => (both.center_pan, both.half_pan, reverse.center_pan, reverse.half_pan),
                _ => (both.center_tilt, both.half_tilt, reverse.center_tilt, reverse.half_tilt),
            };
            prop_assert!((centre - (a + b) / 2.0).abs() < 1e-3);
            // Signed: from the low edge (Left, Bottom) to the high one.
            let (low, high) = match first {
                AreaEdge::Left | AreaEdge::Bottom => (a, b),
                _ => (b, a),
            };
            let want = (high - low) / 2.0;
            let want = if want.abs() >= MIN_AREA_HALF { want } else { MIN_AREA_HALF.copysign(want) };
            prop_assert!((half - want).abs() < 1e-3, "{half} vs {want}");
            prop_assert!((centre - c2).abs() < 1e-3 && (half - h2).abs() < 1e-3);
        }
    }

    /// A focus that was clamped is inside the area and clamping twice
    /// changes nothing.
    #[test]
    fn a_clamped_focus_is_inside_the_area(x in -5.0f32..5.0, y in -5.0f32..5.0, zoom in -1.0f32..3.0) {
        let (cx, cy, cz) = clamp_focus(x, y, zoom);
        prop_assert!((MIN_FOCUS_ZOOM..=1.0).contains(&cz));
        prop_assert!(cx.abs() <= 1.0 - cz + 1e-6 && cy.abs() <= 1.0 - cz + 1e-6);
        prop_assert_eq!(clamp_focus(cx, cy, cz), (cx, cy, cz));
    }
}

// ------------------------------------------------------- virtual console

fn widget(id: u32, kind: WidgetKind, props: WidgetProps) -> klight_model::vc::Widget {
    klight_model::vc::Widget {
        id: WidgetId(id),
        kind,
        props,
        function: None,
        children: Vec::new(),
    }
}

fn console(e: &mut Engine, widgets: Vec<klight_model::vc::Widget>) {
    ok(
        e,
        0,
        Command::SetVirtualConsole {
            console: klight_model::vc::VirtualConsole { widgets },
        },
    );
}

fn on_room_props() -> WidgetProps {
    WidgetProps {
        area: Some(ROOM),
        ..WidgetProps::default()
    }
}

#[test]
fn an_xy_pad_moves_the_center_of_the_focus_and_keeps_its_zoom() {
    let mut e = engine(show());
    console(&mut e, vec![widget(1, WidgetKind::XyPad, on_room_props())]);
    set_focus(&mut e, 0, 0.0, 0.0, 0.5, TimeValue::ZERO);
    // The top right corner of the pad: as far up and right as a half-size
    // rectangle goes.
    ok(
        &mut e,
        1,
        Command::WidgetSetPosition {
            id: WidgetId(1),
            x: 1.0,
            y: 1.0,
        },
    );
    let f = focus_of(&e);
    assert_eq!((f.x, f.y, f.zoom), (0.5, 0.5, 0.5));
    ok(
        &mut e,
        2,
        Command::WidgetSetPosition {
            id: WidgetId(1),
            x: 0.0,
            y: 0.5,
        },
    );
    let f = focus_of(&e);
    assert_eq!((f.x, f.y, f.zoom), (-0.5, 0.0, 0.5));
}

#[test]
fn a_knob_on_an_area_sets_the_zoom_and_keeps_the_center_inside() {
    let mut e = engine(show());
    console(&mut e, vec![widget(1, WidgetKind::Knob, on_room_props())]);
    set_focus(&mut e, 0, 0.0, 0.0, 1.0, TimeValue::ZERO);
    ok(
        &mut e,
        1,
        Command::WidgetSetValue {
            id: WidgetId(1),
            value: 0.5,
        },
    );
    assert!((focus_of(&e).zoom - zoom_from_knob(0.5)).abs() < 1e-6);
    // Placed at the edge of the zoomed rectangle, then zoomed out: the
    // center never leaves the room the new size allows.
    ok(
        &mut e,
        2,
        Command::WidgetSetPosition {
            id: WidgetId(1),
            x: 0.5,
            y: 0.5,
        },
    );
    ok(
        &mut e,
        3,
        Command::WidgetSetValue {
            id: WidgetId(1),
            value: 0.0,
        },
    );
    assert_eq!(focus_of(&e).zoom, 1.0);
    // The full turn is the smallest focus.
    ok(
        &mut e,
        4,
        Command::WidgetSetValue {
            id: WidgetId(1),
            value: 1.0,
        },
    );
    assert!((focus_of(&e).zoom - MIN_FOCUS_ZOOM).abs() < 1e-6);
}

#[test]
fn focus_buttons_reset_and_recall_gliding_for_their_time() {
    use klight_model::vc::{ButtonAction, FocusPreset};
    let mut e = engine(show());
    let button = |id, action, focus| {
        widget(
            id,
            WidgetKind::Button { action },
            WidgetProps {
                focus,
                glide: TimeValue::Ms(1000),
                ..on_room_props()
            },
        )
    };
    console(
        &mut e,
        vec![
            button(1, ButtonAction::ResetFocus, None),
            button(
                2,
                ButtonAction::RecallFocus,
                Some(FocusPreset {
                    x: 0.5,
                    y: -0.25,
                    zoom: 0.5,
                }),
            ),
            button(3, ButtonAction::RecallFocus, None),
        ],
    );
    ok(&mut e, 0, Command::WidgetPress { id: WidgetId(2) });
    e.tick(0);
    // Told where it is going at once, and half way there half way through.
    assert_eq!(focus_of(&e).target_zoom, 0.5);
    e.tick(500 * MS);
    assert!(
        (focus_of(&e).zoom - 0.75).abs() < 1e-3,
        "{:?}",
        focus_of(&e)
    );
    e.tick(1500 * MS);
    let f = focus_of(&e);
    assert_eq!((f.x, f.y, f.zoom), (0.5, -0.25, 0.5));
    ok(&mut e, 2000 * MS, Command::WidgetPress { id: WidgetId(1) });
    e.tick(3100 * MS);
    let f = focus_of(&e);
    assert_eq!((f.x, f.y, f.zoom), (0.0, 0.0, 1.0));
    // A recall button with nothing stored is a mistake the operator is told about.
    let r = err(&mut e, 4000 * MS, Command::WidgetPress { id: WidgetId(3) });
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
}

#[test]
fn focus_widgets_without_an_area_are_refused() {
    let mut e = engine(show());
    console(
        &mut e,
        vec![widget(1, WidgetKind::XyPad, WidgetProps::default())],
    );
    let r = err(
        &mut e,
        1,
        Command::WidgetSetPosition {
            id: WidgetId(1),
            x: 0.5,
            y: 0.5,
        },
    );
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
}

#[test]
fn pad_and_knob_positions_round_trip_with_the_focus() {
    for zoom in [0.05_f32, 0.3, 0.5, 0.9] {
        for (px, py) in [(0.0, 1.0), (0.25, 0.75), (0.5, 0.5), (1.0, 0.0)] {
            let (x, y) = focus_from_pad(px, py, zoom);
            let (bx, by) = pad_from_focus(x, y, zoom);
            assert!(
                (bx - px).abs() < 1e-4 && (by - py).abs() < 1e-4,
                "{zoom} {px} {py}"
            );
        }
        assert!((zoom_from_knob(knob_from_zoom(zoom)) - zoom).abs() < 1e-5);
    }
    // The whole area has no room to move: the middle of the pad.
    assert_eq!(pad_from_focus(0.0, 0.0, 1.0), (0.5, 0.5));
}

// ------------------------------------------------------------- review fixes

#[test]
fn a_pad_holds_the_focus_against_automation() {
    let mut e = engine(show());
    console(&mut e, vec![widget(1, WidgetKind::XyPad, on_room_props())]);
    ok(
        &mut e,
        1,
        Command::WidgetSetPosition {
            id: WidgetId(1),
            x: 1.0,
            y: 1.0,
        },
    );
    let automation = CommandEnvelope {
        id: 9,
        source: CommandSource::Automation {
            name: "auto".into(),
        },
        command: Command::ResetAreaFocus {
            area: ROOM,
            glide: TimeValue::ZERO,
        },
    };
    let r = e.apply(2, automation).result;
    assert!(matches!(r, Err(CommandError::Overridden)), "{r:?}");
}

#[test]
fn an_area_with_widgets_on_it_is_not_deleted_and_a_console_needs_its_areas() {
    let mut e = engine(show());
    console(&mut e, vec![widget(1, WidgetKind::XyPad, on_room_props())]);
    let r = err(&mut e, 1, Command::DeleteArea { area: ROOM });
    assert!(
        matches!(&r, CommandError::InvalidValue { .. }) && format!("{r:?}").contains('1'),
        "{r:?}"
    );
    assert!(e.show().area(ROOM).is_some());
    // And a console cannot name an area that is not there.
    let r = err(
        &mut e,
        2,
        Command::SetVirtualConsole {
            console: klight_model::vc::VirtualConsole {
                widgets: vec![widget(
                    2,
                    WidgetKind::XyPad,
                    WidgetProps {
                        area: Some(AreaId(99)),
                        ..WidgetProps::default()
                    },
                )],
            },
        },
    );
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
    // Once the widget is gone the area can go.
    console(&mut e, Vec::new());
    ok(&mut e, 3, Command::DeleteArea { area: ROOM });
}

#[test]
fn switching_a_movement_between_degrees_and_an_area_keeps_the_shape() {
    let show = show();
    let degrees = MovementEffect {
        area: None,
        relative: true,
        center_pan: 25.0,
        center_tilt: -10.0,
        width: 30.0,
        height: 15.0,
        ..on_room(SPOT1_ONLY)
    };
    let on = switch_movement_area(&show, &degrees, Some(ROOM));
    assert_eq!(on.area, Some(ROOM));
    assert!(!on.relative);
    assert!((on.center_pan - 0.5).abs() < 1e-6, "{on:?}");
    // And back: the same degrees.
    let back = switch_movement_area(&show, &on, None);
    assert_eq!(back.area, None);
    assert!((back.center_pan - 25.0).abs() < 1e-4 && (back.width - 30.0).abs() < 1e-4);
    // Same area: nothing changes.
    assert_eq!(switch_movement_area(&show, &on, Some(ROOM)), on);
    // A place far outside the area stays where the controls reach.
    let far = MovementEffect {
        center_pan: 5000.0,
        width: 5000.0,
        ..degrees
    };
    let clamped = switch_movement_area(&show, &far, Some(ROOM));
    assert!(
        clamped.center_pan <= 1.0 && clamped.width <= 2.0,
        "{clamped:?}"
    );
    // No head of the group is calibrated for the area: the middle of it.
    let mut bare = show.clone();
    bare.fixtures.iter_mut().for_each(|f| f.areas.clear());
    let middle = switch_movement_area(&bare, &degrees, Some(ROOM));
    assert_eq!((middle.center_pan, middle.width), (0.0, 0.5));
}

#[test]
fn a_width_edit_keeps_the_direction_of_the_axis() {
    let inverted = AreaCalibration {
        half_pan: -30.0,
        ..CAL1
    };
    let wider = inverted.with_width(true, 100.0).unwrap();
    assert_eq!(wider.half_pan, -50.0);
    assert_eq!(wider.half_tilt, CAL1.half_tilt);
    let normal = CAL1.with_width(false, 20.0).unwrap();
    assert_eq!(normal.half_tilt, 10.0);
    // Not a number, or narrower than the narrowest area: refused.
    assert!(CAL1.with_width(true, f32::NAN).is_none());
    assert!(CAL1.with_width(true, 0.0).is_none());
    assert!(CAL1.with_width(true, -10.0).is_none());
}

#[test]
fn a_shape_runs_the_other_way_round_on_a_mirrored_area() {
    let mirrored = AreaCalibration {
        half_pan: -CAL1.half_pan,
        ..CAL1
    };
    assert!(mirrored.is_mirrored() && !CAL1.is_mirrored());
    // Both axes backwards is a half turn of the same orientation: not mirrored.
    assert!(!AreaCalibration {
        half_tilt: -CAL1.half_tilt,
        ..mirrored
    }
    .is_mirrored());
    let circle = MovementEffect {
        area: None,
        direction: Direction::Forward,
        rotation: 30.0,
        ..on_room(SPOT1_ONLY)
    };
    let on = movement_on_area(&circle, ROOM, &mirrored);
    assert_eq!(on.direction, Direction::Backward);
    assert_eq!(on.rotation, -30.0);
    // And back: the original shape.
    let back = movement_in_degrees(&on, &mirrored);
    assert_eq!(back.direction, Direction::Forward);
    assert_eq!(back.rotation, 30.0);
    // A head that is not mirrored keeps both.
    let same = movement_on_area(&circle, ROOM, &CAL1);
    assert_eq!((same.direction, same.rotation), (Direction::Forward, 30.0));
}

// ------------------------------------------------- usability follow-ups

#[test]
fn an_xy_pad_sets_the_zoom_like_the_knob_and_still_holds_the_focus() {
    let mut e = engine(show());
    console(&mut e, vec![widget(1, WidgetKind::XyPad, on_room_props())]);
    // 1 is the smallest focus, 0 the whole area, as on the knob.
    ok(
        &mut e,
        1,
        Command::WidgetSetValue {
            id: WidgetId(1),
            value: 1.0,
        },
    );
    assert!((focus_of(&e).zoom - MIN_FOCUS_ZOOM).abs() < 1e-6);
    // The center is unchanged and the pad can move it now.
    ok(
        &mut e,
        2,
        Command::WidgetSetPosition {
            id: WidgetId(1),
            x: 1.0,
            y: 1.0,
        },
    );
    assert!(focus_of(&e).x > 0.5);
    ok(
        &mut e,
        3,
        Command::WidgetSetValue {
            id: WidgetId(1),
            value: 0.0,
        },
    );
    assert_eq!(focus_of(&e).zoom, 1.0);
    assert_eq!((focus_of(&e).x, focus_of(&e).y), (0.0, 0.0));
    // Out of range is refused, and automation cannot take the zoom back.
    let r = err(
        &mut e,
        4,
        Command::WidgetSetValue {
            id: WidgetId(1),
            value: 2.0,
        },
    );
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
    let auto = CommandEnvelope {
        id: 9,
        source: CommandSource::Automation { name: "a".into() },
        command: Command::ResetAreaFocus {
            area: ROOM,
            glide: TimeValue::ZERO,
        },
    };
    assert!(matches!(
        e.apply(5, auto).result,
        Err(CommandError::Overridden)
    ));
}

#[test]
fn the_edges_of_a_calibration_are_where_the_head_was_aimed() {
    use klight_model::AreaEdge::*;
    let c = AreaCalibration::with_edge(None, Left, 30.0, Some(0.0));
    let c = AreaCalibration::with_edge(Some(c), Right, -30.0, Some(0.0));
    assert_eq!(c.edge_value(Left), 30.0);
    assert_eq!(c.edge_value(Right), -30.0);
    assert_eq!((c.edge_value(Bottom), c.edge_value(Top)), (-10.0, 10.0));
    // Setting an edge moves only that one.
    let moved = AreaCalibration::with_edge(Some(c), Left, 10.0, None);
    assert_eq!(moved.edge_value(Left), 10.0);
    assert_eq!(moved.edge_value(Right), -30.0);
}

#[test]
fn an_area_is_driven_while_a_movement_on_it_plays() {
    use klight_engine_core::effects::area_is_driven;
    let mut e = started(show(), on_room(SPOT1_ONLY));
    let snap = e.snapshot();
    assert!(area_is_driven(e.show(), &snap.state.active, ROOM));
    assert!(!area_is_driven(e.show(), &snap.state.active, AreaId(42)));
    ok(&mut e, 5, Command::StopFunction { id: FX });
    let snap = e.snapshot();
    assert!(!area_is_driven(e.show(), &snap.state.active, ROOM));
    // A movement in degrees does not drive the area.
    let mut f = started(
        show(),
        MovementEffect {
            area: None,
            ..on_room(SPOT1_ONLY)
        },
    );
    f.tick(0);
    assert!(!area_is_driven(f.show(), &f.snapshot().state.active, ROOM));
}
