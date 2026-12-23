//! A light nothing moves any more stays where it was (SPEC §8.3): its pan and
//! tilt do not go back to the default of the fixture. The other channels do.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::{Engine, Sandbox};
use klight_fixtures::convert::degrees_to_dmx16;
use klight_model::function::{Direction, MovementShape, RunMode};
use klight_model::*;

const FX: FunctionId = FunctionId(80);
const A: FunctionId = FunctionId(81);
const B: FunctionId = FunctionId(82);
const MS: u64 = 1000;
/// Spot 1: pan at 40 (fine 41), tilt at 42 (fine 43), 540° and 270° of range.
const PAN: usize = 40;
const TILT: usize = 42;

fn word(e: &Engine, address: usize) -> u16 {
    u16::from(dmx(e, address)) << 8 | u16::from(dmx(e, address + 1))
}

fn place(e: &Engine) -> (u16, u16) {
    (word(e, PAN), word(e, TILT))
}

fn at(pan: f32, tilt: f32) -> (u16, u16) {
    (degrees_to_dmx16(pan, 540.0), degrees_to_dmx16(tilt, 270.0))
}

fn assert_at(e: &Engine, (pan, tilt): (u16, u16)) {
    let (p, t) = place(e);
    assert!(
        p.abs_diff(pan) <= 1 && t.abs_diff(tilt) <= 1,
        "{:?} is not {:?}",
        (p, t),
        (pan, tilt)
    );
}

fn position(pan: f32, tilt: f32) -> SceneValue {
    explicit(group(G_SPOTS), AttributeValue::Position { pan, tilt })
}

fn circle(fade_out: TimeValue) -> Function {
    Function {
        id: FX,
        folder: None,
        name: "circle".into(),
        kind: FunctionKind::MovementEffect(MovementEffect {
            group: G_SPOTS,
            shape: MovementShape::Circle,
            center_pan: 20.0,
            center_tilt: 10.0,
            width: 60.0,
            height: 40.0,
            period: TimeValue::Ms(1000),
            phase_spread: 0.0,
            direction: Direction::Forward,
            rotation: 0.0,
            mirror: MovementMirror::None,
            run_mode: RunMode::Loop,
            relative: false,
            area: None,
            fade_in: TimeValue::ZERO,
            fade_out,
        }),
    }
}

fn with(functions: Vec<Function>) -> Engine {
    let mut e = engine(test_show());
    for function in functions {
        ok(&mut e, 0, Command::SetFunction { function });
    }
    e.tick(0);
    e
}

fn start(e: &mut Engine, ms: u64, id: FunctionId) {
    ok(e, ms * MS, Command::StartFunction { id });
    e.tick(ms * MS);
}

fn stop(e: &mut Engine, ms: u64, id: FunctionId) {
    ok(e, ms * MS, Command::StopFunction { id });
    e.tick(ms * MS);
}

#[test]
fn a_stopped_movement_leaves_the_lights_where_they_were() {
    let mut e = with(vec![circle(TimeValue::ZERO)]);
    let default = place(&e);
    start(&mut e, 0, FX);
    e.tick(300 * MS);
    let last = place(&e);
    assert_ne!(last, default);
    stop(&mut e, 310, FX);
    assert_eq!(place(&e), last);
    e.tick(60_000 * MS);
    assert_eq!(place(&e), last, "and it stays there");
}

#[test]
fn a_movement_that_shrinks_ends_at_its_center() {
    let mut e = with(vec![circle(TimeValue::Ms(500))]);
    start(&mut e, 0, FX);
    e.tick(300 * MS);
    stop(&mut e, 310, FX);
    for ms in (320..1500).step_by(10) {
        e.tick(ms * MS);
    }
    let (p, t) = place(&e);
    let (cp, ct) = at(20.0, 10.0);
    // The last tick of the fade is almost, not exactly, on the center.
    assert!(p.abs_diff(cp) < 200 && t.abs_diff(ct) < 200, "{p} {t}");
}

#[test]
fn a_scene_under_the_movement_takes_the_lights_back() {
    let mut e = with(vec![
        circle(TimeValue::ZERO),
        scene(A.0, vec![position(-40.0, 5.0)], 0),
    ]);
    start(&mut e, 0, A);
    start(&mut e, 10, FX);
    e.tick(300 * MS);
    stop(&mut e, 310, FX);
    assert_at(&e, at(-40.0, 5.0));
}

#[test]
fn stopping_everything_leaves_the_lights_where_they_were() {
    let mut e = with(vec![scene(
        A.0,
        vec![
            position(-40.0, 5.0),
            explicit(group(G_SPOTS), intensity(1.0)),
        ],
        0,
    )]);
    let dark: Vec<u8> = (PAN + 4..PAN + 14).map(|a| dmx(&e, a)).collect();
    start(&mut e, 0, A);
    let lit: Vec<u8> = (PAN + 4..PAN + 14).map(|a| dmx(&e, a)).collect();
    assert_ne!(lit, dark);
    ok(&mut e, 100 * MS, Command::StopAll);
    e.tick(100 * MS);
    e.tick(200 * MS);
    assert_at(&e, at(-40.0, 5.0));
    // Only the position stays: the light goes out.
    let after: Vec<u8> = (PAN + 4..PAN + 14).map(|a| dmx(&e, a)).collect();
    assert_eq!(after, dark);
}

#[test]
fn a_scene_fades_from_where_the_lights_stayed() {
    let mut e = with(vec![
        scene(A.0, vec![position(-40.0, 0.0)], 0),
        scene(B.0, vec![position(40.0, 0.0)], 1000),
    ]);
    start(&mut e, 0, A);
    stop(&mut e, 100, A);
    e.tick(200 * MS);
    start(&mut e, 1000, B);
    assert_at(&e, at(-40.0, 0.0));
    e.tick(1500 * MS);
    let half = word(&e, PAN);
    let middle = degrees_to_dmx16(0.0, 540.0);
    assert!(half.abs_diff(middle) < 50, "{half} is not {middle}");
}

#[test]
fn a_change_of_the_show_does_not_move_them() {
    let mut e = with(vec![scene(A.0, vec![position(-40.0, 5.0)], 0)]);
    start(&mut e, 0, A);
    stop(&mut e, 100, A);
    e.tick(200 * MS);
    // A light less before the spots: every channel changes its index.
    ok(&mut e, 300 * MS, Command::UnpatchFixture { id: RGB });
    e.tick(300 * MS);
    assert_at(&e, at(-40.0, 5.0));
}

fn raw(address: usize, value: Option<u8>) -> Command {
    Command::SetChannel {
        universe: U1,
        address: address as u16,
        value,
    }
}

#[test]
fn a_released_channel_stays_too() {
    let mut e = with(vec![]);
    ok(&mut e, 0, raw(PAN, Some(200)));
    e.tick(0);
    ok(&mut e, 100 * MS, raw(PAN, None));
    e.tick(100 * MS);
    e.tick(200 * MS);
    assert_eq!(dmx(&e, PAN), 200);
    // Over a scene, it goes back to what the scene gives.
    let function = scene(A.0, vec![position(-40.0, 5.0)], 0);
    ok(&mut e, 300 * MS, Command::SetFunction { function });
    start(&mut e, 300, A);
    ok(&mut e, 400 * MS, raw(PAN, Some(200)));
    e.tick(400 * MS);
    ok(&mut e, 500 * MS, raw(PAN, None));
    e.tick(500 * MS);
    assert_at(&e, at(-40.0, 5.0));
}

#[test]
fn a_preview_leaves_nothing_behind() {
    let mut e = with(vec![scene(A.0, vec![position(-40.0, 5.0)], 0)]);
    start(&mut e, 0, A);
    stop(&mut e, 100, A);
    let preview = |values| Command::SetPreview {
        values,
        members: vec![group(G_SPOTS)],
    };
    ok(&mut e, 200 * MS, preview(vec![position(50.0, -20.0)]));
    e.tick(200 * MS);
    e.tick(300 * MS);
    assert_at(&e, at(50.0, -20.0));
    ok(&mut e, 400 * MS, preview(vec![]));
    e.tick(400 * MS);
    assert_at(&e, at(-40.0, 5.0));
}

#[test]
fn a_sandbox_opens_with_the_lights_where_they_are() {
    let mut e = with(vec![scene(A.0, vec![position(-40.0, 5.0)], 0)]);
    start(&mut e, 0, A);
    stop(&mut e, 100, A);
    e.tick(200 * MS);
    let sb = Sandbox::open(&e, 200 * MS);
    assert_at(sb.engine(), at(-40.0, 5.0));
}

#[test]
fn a_channel_released_under_a_preview_stays_too() {
    let mut e = with(vec![]);
    let preview = |values| Command::SetPreview {
        values,
        members: vec![group(G_SPOTS)],
    };
    ok(&mut e, 0, preview(vec![position(50.0, -20.0)]));
    e.tick(0);
    // The raw channel is above the preview: it moves the light.
    ok(&mut e, 100 * MS, raw(PAN, Some(200)));
    e.tick(100 * MS);
    assert_eq!(dmx(&e, PAN), 200);
    ok(&mut e, 200 * MS, raw(PAN, None));
    ok(&mut e, 200 * MS, preview(vec![]));
    e.tick(200 * MS);
    assert_eq!(dmx(&e, PAN), 200);
}
