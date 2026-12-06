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
use klight_engine_core::sandbox::Sandbox;
use klight_engine_core::Engine;
use klight_model::vc::{ButtonAction, VirtualConsole, Widget, WidgetKind, WidgetProps};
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

const BTN: WidgetId = WidgetId(1);

fn with_button(e: &mut Engine, action: ButtonAction, function: u32) {
    let console = VirtualConsole {
        widgets: vec![Widget {
            id: BTN,
            kind: WidgetKind::Button { action },
            props: WidgetProps::default(),
            function: Some(FunctionId(function)),
            children: Vec::new(),
        }],
    };
    ok(e, 0, Command::SetVirtualConsole { console });
}

fn start_at(e: &mut Engine, now: u64, id: u32, level: f32) {
    let id = FunctionId(id);
    ok(e, now, Command::SetFunctionLevel { id, level });
    ok(e, now, Command::StartFunction { id });
}

#[test]
fn a_flash_covers_a_scene_only_while_it_is_held() {
    let mut e = rig(vec![
        color_scene(1, 1.0, 0.0, 0.0),
        color_scene(2, 0.0, 0.0, 1.0),
    ]);
    with_button(&mut e, ButtonAction::Flash, 2);
    start(&mut e, 0, 1);
    e.tick(1_000_000);
    let red: Vec<u8> = (1..=8).map(|a| dmx(&e, a)).collect();
    ok(&mut e, 1_000_000, Command::WidgetPress { id: BTN });
    ok(&mut e, 1_500_000, Command::WidgetRelease { id: BTN });
    e.tick(3_000_000);
    assert_eq!(running(&e), vec![1], "the scene under the flash plays on");
    let after: Vec<u8> = (1..=8).map(|a| dmx(&e, a)).collect();
    assert_eq!(after, red);
}

#[test]
fn restarting_a_scene_compares_it_at_the_level_it_keeps() {
    let mut e = rig(vec![dimmer_scene(1, 1.0), dimmer_scene(2, 1.0)]);
    with_button(&mut e, ButtonAction::Restart, 2);
    start(&mut e, 0, 1);
    // At 30% it is lower than the first on an HTP channel: it covers nothing.
    start_at(&mut e, 10, 2, 0.3);
    assert_eq!(running(&e), vec![1, 2]);
    ok(&mut e, 20, Command::WidgetPress { id: BTN });
    assert_eq!(running(&e), vec![1, 2]);
}

#[test]
fn a_restored_state_keeps_every_scene_it_had() {
    let mut e = rig(vec![dimmer_scene(1, 1.0), dimmer_scene(2, 1.0)]);
    start(&mut e, 0, 1);
    start_at(&mut e, 10, 2, 0.3);
    e.tick(1_000_000);
    let state = e.runtime_state();
    assert_eq!(running(&e), vec![1, 2]);
    let mut restored = rig(vec![dimmer_scene(1, 1.0), dimmer_scene(2, 1.0)]);
    assert!(restored.restore(1_000_000, &state).is_empty());
    assert_eq!(running(&restored), vec![1, 2]);
}

#[test]
fn a_scene_the_sandbox_user_detached_is_not_stopped_by_the_live() {
    let mut live = rig(vec![
        color_scene(1, 1.0, 0.0, 0.0),
        color_scene(2, 0.0, 0.0, 1.0),
    ]);
    start(&mut live, 0, 1);
    live.tick(1_000_000);
    let mut sb = Sandbox::open(&live, 1_000_000);
    // The user takes the first scene over in the sandbox.
    let r = sb.apply(
        1_000_000,
        &live.runtime_state(),
        CommandEnvelope {
            id: 1,
            source: CommandSource::LocalUi,
            command: Command::SetFunctionLevel {
                id: FunctionId(1),
                level: 1.0,
            },
        },
    );
    assert!(r.result.is_ok(), "{r:?}");
    assert!(sb.detached().functions.contains(&FunctionId(1)));
    // The live starts the second: on stage it covers the first.
    let env = CommandEnvelope {
        id: 2,
        source: CommandSource::Internal,
        command: Command::StartFunction { id: FunctionId(2) },
    };
    assert!(live.apply(2_000_000, env.clone()).result.is_ok());
    sb.mirror(2_000_000, &env).unwrap();
    assert_eq!(running(&live), vec![2]);
    assert_eq!(
        running(sb.engine()),
        vec![1, 2],
        "the detached one plays on"
    );
}
