//! A scene that a later one covers entirely is stopped: the DMX output only
//! shows the later one, so the first must not be listed as running.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::*;

const FADE_MS: u32 = 100;

fn tint(r: f32, g: f32, b: f32) -> AttributeValue {
    AttributeValue::Color {
        color: Color { r, g, b },
    }
}

fn color_scene(id: u32, r: f32, g: f32, b: f32) -> Function {
    scene(id, vec![explicit(fixture(RGB), tint(r, g, b))], FADE_MS)
}

fn dimmer_scene(id: u32, level: f32) -> Function {
    scene(id, vec![explicit(fixture(DIM1), intensity(level))], FADE_MS)
}

fn rig(functions: Vec<Function>) -> Engine {
    let mut e = engine(test_show());
    for function in functions {
        ok(&mut e, 0, Command::SetFunction { function });
    }
    e
}

fn start(e: &mut Engine, now: u64, id: u32) {
    ok(e, now, Command::StartFunction { id: FunctionId(id) });
}

fn running(e: &Engine) -> Vec<u32> {
    let mut ids: Vec<u32> = e.runtime_state().active.iter().map(|a| a.id.0).collect();
    ids.sort_unstable();
    ids
}

#[test]
fn a_color_scene_replaces_the_one_it_covers() {
    let mut e = rig(vec![
        color_scene(1, 1.0, 0.0, 0.0),
        color_scene(2, 0.0, 0.0, 1.0),
    ]);
    start(&mut e, 0, 1);
    e.tick(1_000_000);
    start(&mut e, 1_000_000, 2);
    assert_eq!(running(&e), vec![2]);
    // The first fades out under the second, so the output ends up blue.
    e.tick(2_000_000);
    assert_eq!(running(&e), vec![2]);
}

#[test]
fn the_output_is_what_the_later_scene_gives() {
    let mut e = rig(vec![
        color_scene(1, 1.0, 0.0, 0.0),
        color_scene(2, 0.0, 0.0, 1.0),
    ]);
    start(&mut e, 0, 1);
    start(&mut e, 1_000, 2);
    e.tick(2_000_000);
    let bytes: Vec<u8> = (1..=8).map(|a| dmx(&e, a)).collect();
    let mut only = rig(vec![color_scene(2, 0.0, 0.0, 1.0)]);
    start(&mut only, 0, 2);
    only.tick(2_000_000);
    let expected: Vec<u8> = (1..=8).map(|a| dmx(&only, a)).collect();
    assert_eq!(bytes, expected);
}

#[test]
fn a_scene_with_a_channel_left_free_keeps_running() {
    let both = scene(
        1,
        vec![
            explicit(fixture(RGB), tint(1.0, 0.0, 0.0)),
            explicit(fixture(DIM1), intensity(1.0)),
        ],
        FADE_MS,
    );
    let mut e = rig(vec![both, color_scene(2, 0.0, 0.0, 1.0)]);
    start(&mut e, 0, 1);
    start(&mut e, 10, 2);
    assert_eq!(running(&e), vec![1, 2]);
}

#[test]
fn the_highest_intensity_wins_so_only_a_brighter_scene_covers() {
    let mut e = rig(vec![
        dimmer_scene(1, 1.0),
        dimmer_scene(2, 0.5),
        dimmer_scene(3, 1.0),
    ]);
    start(&mut e, 0, 1);
    // HTP: the first one still gives the highest value.
    start(&mut e, 10, 2);
    assert_eq!(running(&e), vec![1, 2]);
    // A scene at full covers both.
    start(&mut e, 20, 3);
    assert_eq!(running(&e), vec![3]);
}

#[test]
fn scenes_on_different_lights_run_together() {
    let other = scene(2, vec![explicit(fixture(DIM2), intensity(1.0))], FADE_MS);
    let mut e = rig(vec![dimmer_scene(1, 1.0), other]);
    start(&mut e, 0, 1);
    start(&mut e, 10, 2);
    assert_eq!(running(&e), vec![1, 2]);
}
