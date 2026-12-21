//! Live overrides of an effect from an animation widget (SPEC §7.6,
//! *Animation widget*).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_fixtures::convert::degrees_to_dmx16;
use klight_model::function::{Direction, MovementShape, RunMode};
use klight_model::*;

const FAN: FunctionId = FunctionId(30);
const CHASE: FunctionId = FunctionId(40);
const RAINBOW: FunctionId = FunctionId(41);
const SCENE: FunctionId = FunctionId(1);
const STEPS: FunctionId = FunctionId(50);
const MS: u64 = 1000;

fn function(id: FunctionId, kind: FunctionKind) -> Function {
    Function {
        id,
        folder: None,
        name: format!("f{}", id.0),
        kind,
    }
}

fn fan() -> MovementEffect {
    MovementEffect {
        group: G_SPOTS,
        shape: MovementShape::Fan { hold: 0 },
        center_pan: 0.0,
        center_tilt: 0.0,
        width: 60.0,
        height: 20.0,
        period: TimeValue::Ms(1000),
        phase_spread: 0.0,
        direction: Direction::Forward,
        rotation: 0.0,
        mirror: MovementMirror::None,
        run_mode: RunMode::Loop,
        relative: false,
        area: None,
        fade_in: TimeValue::ZERO,
        fade_out: TimeValue::ZERO,
    }
}

fn matrix(algorithm: MatrixAlgorithm) -> FunctionKind {
    FunctionKind::MatrixEffect(MatrixEffect {
        group: G_PIXELS,
        algorithm,
        step: TimeValue::Ms(4000),
        direction: Direction::Forward,
        axis: MatrixAxis::Horizontal,
        controls: MatrixControls::Color,
        run_mode: RunMode::Loop,
        fade_in: TimeValue::ZERO,
        fade_out: TimeValue::ZERO,
    })
}

const RED: Color = Color::RED;
const BLUE: Color = Color::BLUE;

/// A fan on the two spots, a red chase on a blue background over the four
/// pixels of the bar, a rainbow, a scene and a chaser stepping through the
/// chase.
fn rig() -> Engine {
    let mut e = engine(test_show());
    let chaser = FunctionKind::Chaser(Chaser {
        steps: vec![ChaserStep {
            scene: CHASE,
            hold: None,
            fade: None,
        }],
        hold: TimeValue::Ms(60_000),
        fade: TimeValue::ZERO,
        direction: Direction::Forward,
        run_mode: RunMode::Loop,
        ..Default::default()
    });
    for f in [
        scene(SCENE.0, vec![explicit(fixture(DIM1), intensity(1.0))], 0),
        function(FAN, FunctionKind::MovementEffect(fan())),
        function(
            CHASE,
            matrix(MatrixAlgorithm::Chase {
                color: RED,
                background: BLUE,
                width: 1,
                tail: 0,
            }),
        ),
        function(RAINBOW, matrix(MatrixAlgorithm::Rainbow { spread: 1.0 })),
        function(STEPS, chaser),
    ] {
        ok(&mut e, 0, Command::SetFunction { function: f });
    }
    e
}

fn set(e: &mut Engine, id: FunctionId, value: EffectOverride) {
    ok(e, 0, Command::SetEffectOverride { id, value });
}

/// 16-bit pan of the spot whose pan channel is at `address`.
fn pan(e: &Engine, address: usize) -> u16 {
    u16::from(dmx(e, address)) << 8 | u16::from(dmx(e, address + 1))
}

fn near(a: u16, b: u16) -> bool {
    a.abs_diff(b) <= 2
}

/// Red, green and blue of pixel `h` of the bar.
fn pixel(e: &Engine, h: usize) -> [u8; 3] {
    [
        dmx(e, 100 + 3 * h),
        dmx(e, 101 + 3 * h),
        dmx(e, 102 + 3 * h),
    ]
}

fn open_at(e: &mut Engine) -> u16 {
    // Open half way through the cycle.
    e.tick(500 * MS);
    pan(e, 40)
}

#[test]
fn opening_widens_a_fan_and_size_scales_it() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: FAN });
    assert!(near(open_at(&mut e), degrees_to_dmx16(-30.0, 540.0)));
    set(&mut e, FAN, EffectOverride::Opening(2.0));
    assert!(near(open_at(&mut e), degrees_to_dmx16(-60.0, 540.0)));
    set(&mut e, FAN, EffectOverride::Size(0.5));
    assert!(near(open_at(&mut e), degrees_to_dmx16(-30.0, 540.0)));
    set(&mut e, FAN, EffectOverride::Opening(1.0));
    assert!(near(open_at(&mut e), degrees_to_dmx16(-15.0, 540.0)));
}

#[test]
fn center_width_and_height_place_a_movement_and_size_scales_on_top() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: FAN });
    set(&mut e, FAN, EffectOverride::CenterPan(10.0));
    assert!(near(open_at(&mut e), degrees_to_dmx16(-20.0, 540.0)));
    set(&mut e, FAN, EffectOverride::Width(120.0));
    assert!(near(open_at(&mut e), degrees_to_dmx16(-50.0, 540.0)));
    // Size is a multiplier of the width set from the pad.
    set(&mut e, FAN, EffectOverride::Size(0.5));
    assert!(near(open_at(&mut e), degrees_to_dmx16(-20.0, 540.0)));
    let o = e.snapshot().state.effect_overrides[0];
    assert_eq!((o.center_pan, o.width), (Some(10.0), Some(120.0)));
    ok(&mut e, 0, Command::ResetEffectOverrides { id: FAN });
    assert!(near(open_at(&mut e), degrees_to_dmx16(-30.0, 540.0)));
}

#[test]
fn the_frame_is_clamped_to_the_editor_ranges_and_to_the_area() {
    let mut e = rig();
    set(&mut e, FAN, EffectOverride::CenterPan(1000.0));
    set(&mut e, FAN, EffectOverride::Width(-5.0));
    let o = e.snapshot().state.effect_overrides[0];
    assert_eq!((o.center_pan, o.width), (Some(270.0), Some(0.0)));
    err(
        &mut e,
        0,
        Command::SetEffectOverride {
            id: FAN,
            value: EffectOverride::Height(f32::NAN),
        },
    );
    // Matrix effects have no frame.
    err(
        &mut e,
        0,
        Command::SetEffectOverride {
            id: CHASE,
            value: EffectOverride::CenterTilt(1.0),
        },
    );
}

#[test]
fn the_saved_effect_does_not_change_and_reset_goes_back_to_it() {
    let mut e = rig();
    let saved = Show::clone(e.show());
    ok(&mut e, 0, Command::StartFunction { id: FAN });
    set(&mut e, FAN, EffectOverride::Opening(2.0));
    assert_eq!(**e.show(), saved);
    let state = &e.snapshot().state;
    assert_eq!(state.effect_overrides.len(), 1);
    assert_eq!(state.effect_overrides[0].opening, Some(2.0));
    ok(&mut e, 0, Command::ResetEffectOverrides { id: FAN });
    assert!(e.snapshot().state.effect_overrides.is_empty());
    assert!(near(open_at(&mut e), degrees_to_dmx16(-30.0, 540.0)));
    // Not an edit: undo takes back the last edit (the rig's chaser), not
    // the override.
    set(&mut e, FAN, EffectOverride::Size(0.5));
    ok(&mut e, 0, Command::Undo);
    assert!(e.show().function(STEPS).is_none());
    assert_eq!(e.snapshot().state.effect_overrides[0].size, Some(0.5));
}

#[test]
fn colors_chase_width_and_level_change_a_matrix() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(100 * MS);
    assert_eq!(pixel(&e, 0), [255, 0, 0]);
    assert_eq!(pixel(&e, 1), [0, 0, 255]);
    set(&mut e, CHASE, EffectOverride::Color1(Color::GREEN));
    set(&mut e, CHASE, EffectOverride::Color2(Color::BLACK));
    e.tick(200 * MS);
    assert_eq!(pixel(&e, 0), [0, 255, 0]);
    assert_eq!(pixel(&e, 1), [0, 0, 0]);
    set(&mut e, CHASE, EffectOverride::ChaseWidth(2));
    e.tick(300 * MS);
    assert_eq!(pixel(&e, 1), [0, 255, 0]);
    assert_eq!(pixel(&e, 2), [0, 0, 0]);
}

#[test]
fn level_scales_the_output_of_a_matrix() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    set(&mut e, CHASE, EffectOverride::Level(0.0));
    e.tick(100 * MS);
    // The bar has no dimmer: its colors go through the virtual one.
    assert_eq!(pixel(&e, 0), [0, 0, 0]);
    set(&mut e, CHASE, EffectOverride::Level(1.0));
    e.tick(200 * MS);
    assert_eq!(pixel(&e, 0), [255, 0, 0]);
}

#[test]
fn spread_changes_a_rainbow() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: RAINBOW });
    e.tick(100 * MS);
    let before: Vec<_> = (0..4).map(|h| pixel(&e, h)).collect();
    set(&mut e, RAINBOW, EffectOverride::Spread(4.0));
    e.tick(100 * MS);
    let after: Vec<_> = (0..4).map(|h| pixel(&e, h)).collect();
    assert_eq!(before[0], after[0]);
    assert_ne!(before[1], after[1]);
}

#[test]
fn overrides_apply_where_the_effect_plays_and_survive_a_restart() {
    let mut e = rig();
    set(&mut e, CHASE, EffectOverride::Color1(Color::GREEN));
    // Set while stopped, it is there when the chaser plays the chase.
    ok(&mut e, 0, Command::StartFunction { id: STEPS });
    e.tick(100 * MS);
    assert_eq!(pixel(&e, 0), [0, 255, 0]);
    ok(&mut e, 100 * MS, Command::StopFunction { id: STEPS });
    ok(&mut e, 100 * MS, Command::StartFunction { id: CHASE });
    e.tick(200 * MS);
    assert_eq!(pixel(&e, 0), [0, 255, 0]);
    // And after the engine restarts.
    let state = e.snapshot().state.clone();
    let mut again = rig();
    assert!(again.restore(200 * MS, &state).is_empty());
    again.tick(300 * MS);
    assert_eq!(pixel(&again, 0), [0, 255, 0]);
}

#[test]
fn loading_a_show_or_removing_the_effect_drops_them() {
    let mut e = rig();
    set(&mut e, CHASE, EffectOverride::Level(0.5));
    set(&mut e, FAN, EffectOverride::Size(0.5));
    ok(&mut e, 0, Command::RemoveFunction { id: CHASE });
    assert_eq!(e.snapshot().state.effect_overrides.len(), 1);
    let show = Show::clone(e.show());
    ok(
        &mut e,
        0,
        Command::LoadShow {
            show: Box::new(show),
        },
    );
    assert!(e.snapshot().state.effect_overrides.is_empty());
}

#[test]
fn controls_the_effect_does_not_have_and_bad_values_are_errors() {
    let mut e = rig();
    let bad = |e: &mut Engine, id, value| {
        err(e, 0, Command::SetEffectOverride { id, value });
    };
    bad(&mut e, FAN, EffectOverride::Color1(RED));
    bad(&mut e, FAN, EffectOverride::Level(0.5));
    bad(&mut e, CHASE, EffectOverride::Size(1.0));
    bad(&mut e, CHASE, EffectOverride::Spread(2.0));
    bad(&mut e, RAINBOW, EffectOverride::Color1(RED));
    bad(&mut e, RAINBOW, EffectOverride::ChaseWidth(3));
    bad(&mut e, SCENE, EffectOverride::Level(0.5));
    bad(&mut e, FunctionId(999), EffectOverride::Level(0.5));
    bad(&mut e, CHASE, EffectOverride::Level(f32::NAN));
    err(&mut e, 0, Command::ResetEffectOverrides { id: SCENE });
    assert!(e.snapshot().state.effect_overrides.is_empty());
    // Out of range is clamped, not refused.
    set(&mut e, CHASE, EffectOverride::ChaseWidth(99));
    set(&mut e, FAN, EffectOverride::Size(9.0));
    let o = &e.snapshot().state.effect_overrides;
    assert_eq!(o[0].chase_width, Some(16));
    assert_eq!(o[1].size, Some(2.0));
}

#[test]
fn overrides_the_effect_no_longer_has_are_dropped_when_it_is_edited() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    set(&mut e, CHASE, EffectOverride::Color1(Color::GREEN));
    set(&mut e, CHASE, EffectOverride::ChaseWidth(2));
    set(&mut e, CHASE, EffectOverride::Level(0.5));
    let mut kind = matrix(MatrixAlgorithm::Chase {
        color: RED,
        background: BLUE,
        width: 1,
        tail: 0,
    });
    if let FunctionKind::MatrixEffect(m) = &mut kind {
        m.controls = MatrixControls::Dimmer;
    }
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: function(CHASE, kind),
        },
    );
    // A dimmer effect has no colors: the one set stops counting, the others
    // stay.
    let o = &e.snapshot().state.effect_overrides;
    assert_eq!(o.len(), 1);
    assert_eq!(o[0].color1, None);
    assert_eq!(o[0].chase_width, Some(2));
    assert_eq!(o[0].level, Some(0.5));
}

#[test]
fn two_entries_for_one_effect_are_reported_when_restoring() {
    let mut e = rig();
    set(&mut e, CHASE, EffectOverride::Level(0.5));
    let mut state = e.snapshot().state.clone();
    state.effect_overrides.push(state.effect_overrides[0]);
    let mut again = rig();
    let warnings = again.restore(0, &state);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(again.snapshot().state.effect_overrides.len(), 1);
}

#[test]
fn a_dimmer_matrix_has_no_colors() {
    let mut e = rig();
    let mut kind = matrix(MatrixAlgorithm::Chase {
        color: RED,
        background: BLUE,
        width: 1,
        tail: 0,
    });
    if let FunctionKind::MatrixEffect(m) = &mut kind {
        m.controls = MatrixControls::Dimmer;
    }
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: function(CHASE, kind),
        },
    );
    err(
        &mut e,
        0,
        Command::SetEffectOverride {
            id: CHASE,
            value: EffectOverride::Color1(RED),
        },
    );
    set(&mut e, CHASE, EffectOverride::ChaseWidth(2));
}

#[test]
fn the_pad_draws_the_width_without_the_opening_of_a_fan() {
    // `framed` is what plays: the opening multiplies the width. The pad edits
    // the width itself, so it must not be given the product (dragging the
    // handle would write it back, to be multiplied again).
    let mut o = EffectOverrides::new(FAN);
    assert!(o.set(EffectOverride::Width(100.0)));
    assert!(o.set(EffectOverride::Opening(0.5)));
    let saved = fan();
    assert_eq!(o.framed(&saved).unwrap().width, 50.0);
    assert_eq!(o.framed_frame(&saved).unwrap().width, 100.0);
    assert!(EffectOverrides::new(FAN).framed_frame(&saved).is_none());
}
