//! Speed of a running function (SPEC §7.6, *Function speed*).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::function::{Direction, RunMode};
use klight_model::vc::{
    widget_light, ButtonAction, SliderMode, VirtualConsole, Widget, WidgetKind, WidgetLight,
    WidgetProps,
};
use klight_model::*;

const CHASE: FunctionId = FunctionId(10);
const FX: FunctionId = FunctionId(40);
const BEAT_FX: FunctionId = FunctionId(41);
const MS: u64 = 1000;

fn function(id: FunctionId, name: &str, kind: FunctionKind) -> Function {
    Function {
        id,
        folder: None,
        name: name.into(),
        kind,
    }
}

/// The time of a step of a chase over the four pixels of the bar, for a
/// cycle of `period`.
fn per_pixel(period: TimeValue) -> TimeValue {
    match period {
        TimeValue::Ms(ms) => TimeValue::Ms(ms / 4),
        TimeValue::Beats(b) => TimeValue::Beats(b / 4.0),
    }
}

fn chase_effect(period: TimeValue) -> FunctionKind {
    FunctionKind::MatrixEffect(MatrixEffect {
        group: G_PIXELS,
        algorithm: MatrixAlgorithm::Chase {
            color: Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
            },
            background: Color::BLACK,
            width: 1,
            tail: 0,
        },
        step: per_pixel(period),
        direction: Direction::Forward,
        axis: MatrixAxis::Horizontal,
        controls: MatrixControls::Color,
        run_mode: RunMode::Loop,
        fade_in: TimeValue::ZERO,
        fade_out: TimeValue::ZERO,
    })
}

/// Three scenes on DIM1, DIM2 and the RGB par's red; a chaser over them
/// with 1 beat holds (500 ms at 120 BPM); a matrix chase over the four
/// pixels of the bar taking 4 s (1 s a pixel) and one taking 4 beats.
fn rig() -> Engine {
    let mut e = engine(test_show());
    for (id, t) in [(1, fixture(DIM1)), (2, fixture(DIM2)), (3, fixture(RGB))] {
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: scene(id, vec![explicit(t, intensity(1.0))], 0),
            },
        );
    }
    let step = |scene| ChaserStep {
        scene: FunctionId(scene),
        hold: None,
        fade: None,
    };
    let chaser = FunctionKind::Chaser(Chaser {
        steps: vec![step(1), step(2), step(3)],
        hold: TimeValue::Beats(1.0),
        fade: TimeValue::ZERO,
        direction: Direction::Forward,
        run_mode: RunMode::Loop,
        ..Default::default()
    });
    for f in [
        function(CHASE, "chase", chaser),
        function(FX, "pixels", chase_effect(TimeValue::Ms(4000))),
        function(
            BEAT_FX,
            "pixels in beats",
            chase_effect(TimeValue::Beats(4.0)),
        ),
    ] {
        ok(&mut e, 0, Command::SetFunction { function: f });
    }
    ok(&mut e, 0, Command::SetBpm { bpm: 120.0 });
    e
}

fn speed(e: &mut Engine, now: u64, id: FunctionId, speed: f32) {
    ok(e, now, Command::SetFunctionSpeed { id, speed });
}

/// The pixel of the bar the chase is on (a pixel is three channels from 100).
fn pixel(e: &Engine) -> Option<usize> {
    (0..4).find(|h| dmx(e, 100 + 3 * h) == 255)
}

fn pixel_at(e: &mut Engine, now: u64) -> Option<usize> {
    e.tick(now);
    pixel(e)
}

fn active(e: &Engine, f: FunctionId) -> Option<ActiveFunction> {
    e.snapshot()
        .state
        .active
        .iter()
        .find(|a| a.id == f)
        .cloned()
}

fn position(e: &Engine, f: FunctionId) -> Option<u32> {
    active(e, f).and_then(|a| a.position)
}

#[test]
fn double_speed_halves_the_period_of_an_effect() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: FX });
    speed(&mut e, 0, FX, 2.0);
    assert_eq!(pixel_at(&mut e, 400 * MS), Some(0));
    assert_eq!(pixel_at(&mut e, 600 * MS), Some(1));
    assert_eq!(pixel_at(&mut e, 1_100 * MS), Some(2));
    assert_eq!(pixel_at(&mut e, 1_600 * MS), Some(3));
    // A whole cycle in 2 s.
    assert_eq!(pixel_at(&mut e, 2_100 * MS), Some(0));
}

#[test]
fn half_speed_doubles_it() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: FX });
    speed(&mut e, 0, FX, 0.5);
    assert_eq!(pixel_at(&mut e, 1_900 * MS), Some(0));
    assert_eq!(pixel_at(&mut e, 2_100 * MS), Some(1));
}

#[test]
fn a_change_of_speed_goes_on_from_where_the_effect_is() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: FX });
    assert_eq!(pixel_at(&mut e, 1_500 * MS), Some(1));
    speed(&mut e, 1_500 * MS, FX, 2.0);
    // No jump: from 1.5 s into the cycle it goes on twice as fast.
    assert_eq!(pixel_at(&mut e, 1_500 * MS), Some(1));
    assert_eq!(pixel_at(&mut e, 1_700 * MS), Some(1));
    assert_eq!(pixel_at(&mut e, 1_800 * MS), Some(2));
    speed(&mut e, 1_800 * MS, FX, 1.0);
    // 2.1 s in at 1.8 s: pixel 3 at 2.7 s.
    assert_eq!(pixel_at(&mut e, 2_600 * MS), Some(2));
    assert_eq!(pixel_at(&mut e, 2_800 * MS), Some(3));
}

#[test]
fn an_effect_in_beats_comes_back_on_the_beat_grid() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: BEAT_FX });
    // A pixel a beat (500 ms): ×2 on beat 1 and ×1 on beat 2 makes it
    // three beats ahead of the start, still changing on the beats.
    speed(&mut e, 500 * MS, BEAT_FX, 2.0);
    speed(&mut e, 1_000 * MS, BEAT_FX, 1.0);
    assert_eq!(pixel_at(&mut e, 1_010 * MS), Some(3));
    assert_eq!(pixel_at(&mut e, 1_490 * MS), Some(3));
    assert_eq!(pixel_at(&mut e, 1_510 * MS), Some(0));
    assert_eq!(pixel_at(&mut e, 1_990 * MS), Some(0));
    assert_eq!(pixel_at(&mut e, 2_010 * MS), Some(1));
}

#[test]
fn a_chaser_steps_twice_as_fast() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    speed(&mut e, 0, CHASE, 2.0);
    let mut seen = Vec::new();
    // A tick makes one step at most: tick as the engine does.
    for t in (1..=100).map(|n| n * 10 * MS) {
        e.tick(t);
        seen.push(position(&e, CHASE));
    }
    // 250 ms a step: step 1 from 250 ms, step 2 from 500 ms, step 0 again
    // from 750 ms.
    assert_eq!(seen[23], Some(0));
    assert_eq!(seen[25], Some(1));
    assert_eq!(seen[50], Some(2));
    assert_eq!(seen[75], Some(0));
    // At 1 s it is 2 s into the chase: step 1 again.
    assert_eq!(seen[99], Some(1));
}

#[test]
fn the_speed_is_published_and_kept_through_a_pause() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: FX });
    assert_eq!(active(&e, FX).unwrap().speed, 1.0);
    speed(&mut e, 0, FX, 4.0);
    assert_eq!(active(&e, FX).unwrap().speed, 4.0);
    // 250 ms a pixel; paused from 300 ms to 1 s.
    assert_eq!(pixel_at(&mut e, 300 * MS), Some(1));
    ok(&mut e, 300 * MS, Command::CuePause { id: FX });
    assert_eq!(pixel_at(&mut e, 900 * MS), Some(1));
    ok(&mut e, 1_000 * MS, Command::CuePause { id: FX });
    assert_eq!(active(&e, FX).unwrap().speed, 4.0);
    assert_eq!(pixel_at(&mut e, 1_150 * MS), Some(1));
    assert_eq!(pixel_at(&mut e, 1_250 * MS), Some(2));
}

#[test]
fn a_change_of_speed_while_paused_applies_from_the_resume() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: FX });
    ok(&mut e, 500 * MS, Command::CuePause { id: FX });
    speed(&mut e, 700 * MS, FX, 2.0);
    assert_eq!(pixel_at(&mut e, 900 * MS), Some(0));
    ok(&mut e, 1_000 * MS, Command::CuePause { id: FX });
    // 0.5 s into the cycle at the resume, then twice as fast.
    assert_eq!(pixel_at(&mut e, 1_200 * MS), Some(0));
    assert_eq!(pixel_at(&mut e, 1_300 * MS), Some(1));
}

#[test]
fn a_function_that_stops_goes_back_to_speed_one() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: FX });
    speed(&mut e, 0, FX, 2.0);
    e.tick(100 * MS);
    ok(&mut e, 100 * MS, Command::StopFunction { id: FX });
    e.tick(200 * MS);
    assert!(active(&e, FX).is_none());
    ok(&mut e, 200 * MS, Command::StartFunction { id: FX });
    assert_eq!(active(&e, FX).unwrap().speed, 1.0);
    assert_eq!(pixel_at(&mut e, 1_100 * MS), Some(0));
}

#[test]
fn speeds_out_of_range_and_stopped_functions_are_errors() {
    let mut e = rig();
    let c = |speed| Command::SetFunctionSpeed { id: FX, speed };
    // Not running.
    err(&mut e, 0, c(2.0));
    ok(&mut e, 0, Command::StartFunction { id: FX });
    for bad in [0.0, -1.0, 1.0 / 32.0, 17.0, f32::NAN, f32::INFINITY] {
        err(&mut e, 0, c(bad));
    }
    assert_eq!(active(&e, FX).unwrap().speed, 1.0);
    // The bounds themselves are fine.
    ok(&mut e, 0, c(1.0 / 16.0));
    ok(&mut e, 0, c(16.0));
    err(
        &mut e,
        0,
        Command::SetFunctionSpeed {
            id: FunctionId(999),
            speed: 1.0,
        },
    );
}

#[test]
fn the_speed_is_restored_after_a_restart() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: FX });
    speed(&mut e, 0, FX, 2.0);
    e.tick(100 * MS);
    let state = e.snapshot().state.clone();
    let mut again = rig();
    assert!(again.restore(100 * MS, &state).is_empty());
    assert_eq!(active(&again, FX).unwrap().speed, 2.0);
    // Restored without its phase: 2 s a cycle from the restore on.
    assert_eq!(pixel_at(&mut again, 650 * MS), Some(1));
}

#[test]
fn a_saved_speed_out_of_range_is_restored_at_one_with_a_warning() {
    let mut e = rig();
    ok(&mut e, 0, Command::StartFunction { id: FX });
    let mut state = e.snapshot().state.clone();
    for a in &mut state.active {
        a.speed = 0.0;
    }
    let mut again = rig();
    let warnings = again.restore(100 * MS, &state);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("speed"), "{warnings:?}");
    assert_eq!(active(&again, FX).unwrap().speed, 1.0);
}

// ---- Widgets ----

const BTN: WidgetId = WidgetId(1);
const FADER: WidgetId = WidgetId(2);

fn console(e: &mut Engine, factor: f32) {
    let props = WidgetProps {
        speed: factor,
        ..WidgetProps::default()
    };
    let widgets = vec![
        Widget {
            id: BTN,
            kind: WidgetKind::Button {
                action: ButtonAction::Speed,
            },
            props,
            function: Some(FX),
            children: Vec::new(),
        },
        Widget {
            id: FADER,
            kind: WidgetKind::Slider {
                mode: SliderMode::Speed,
            },
            props: WidgetProps::default(),
            function: Some(FX),
            children: Vec::new(),
        },
    ];
    ok(
        e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole { widgets },
        },
    );
}

fn light(e: &Engine, id: WidgetId) -> WidgetLight {
    let w = e.show().virtual_console.find(id).unwrap().clone();
    widget_light(
        &w,
        false,
        &e.snapshot().state.active,
        &[],
        &Default::default(),
    )
}

#[test]
fn a_speed_button_sets_its_factor_and_is_lit_while_it_holds() {
    let mut e = rig();
    console(&mut e, 2.0);
    // Nothing to speed up.
    err(&mut e, 0, Command::WidgetPress { id: BTN });
    ok(&mut e, 0, Command::StartFunction { id: FX });
    assert_eq!(light(&e, BTN), WidgetLight::Off);
    ok(&mut e, 0, Command::WidgetPress { id: BTN });
    ok(&mut e, 0, Command::WidgetRelease { id: BTN });
    assert_eq!(active(&e, FX).unwrap().speed, 2.0);
    assert_eq!(light(&e, BTN), WidgetLight::On);
    assert_eq!(pixel_at(&mut e, 600 * MS), Some(1));
    speed(&mut e, 600 * MS, FX, 1.0);
    assert_eq!(light(&e, BTN), WidgetLight::Off);
}

#[test]
fn a_speed_fader_goes_from_a_quarter_to_four_times() {
    let mut e = rig();
    console(&mut e, 2.0);
    ok(&mut e, 0, Command::StartFunction { id: FX });
    let set = |e: &mut Engine, value| {
        ok(e, 0, Command::WidgetSetValue { id: FADER, value });
        active(e, FX).unwrap().speed
    };
    assert_eq!(set(&mut e, 0.0), 0.25);
    assert_eq!(set(&mut e, 0.25), 0.5);
    assert_eq!(set(&mut e, 0.5), 1.0);
    assert_eq!(set(&mut e, 0.75), 2.0);
    assert_eq!(set(&mut e, 1.0), 4.0);
    err(
        &mut e,
        0,
        Command::WidgetSetValue {
            id: FADER,
            value: f32::NAN,
        },
    );
}

#[test]
fn a_speed_button_needs_a_speed_a_function_can_run_at() {
    let mut e = rig();
    for factor in [0.0, 0.03, 32.0, f32::NAN] {
        let props = WidgetProps {
            speed: factor,
            ..WidgetProps::default()
        };
        let widget = Widget {
            id: BTN,
            kind: WidgetKind::Button {
                action: ButtonAction::Speed,
            },
            props,
            function: Some(FX),
            children: Vec::new(),
        };
        err(
            &mut e,
            0,
            Command::SetVirtualConsole {
                console: VirtualConsole {
                    widgets: vec![widget],
                },
            },
        );
    }
    // The ends of the range are fine.
    console(&mut e, 16.0);
    console(&mut e, 1.0 / 16.0);
}

#[test]
fn a_speed_fader_on_a_stopped_function_does_nothing() {
    let mut e = rig();
    console(&mut e, 2.0);
    // Moving the fader while the function is stopped is not an error: there
    // is just nothing to speed up.
    for value in [0.0, 0.5, 1.0] {
        ok(&mut e, 0, Command::WidgetSetValue { id: FADER, value });
    }
    assert!(active(&e, FX).is_none());
    // A value out of range is still refused.
    err(
        &mut e,
        0,
        Command::WidgetSetValue {
            id: FADER,
            value: f32::NAN,
        },
    );
}
