//! Buttons that act on a function beyond Toggle and Flash: Restart, Pause,
//! Next and Previous (SPEC §7.6).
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
    widget_light, ButtonAction, VirtualConsole, Widget, WidgetKind, WidgetLight, WidgetProps,
};
use klight_model::*;

const CHASE: FunctionId = FunctionId(10);
const CUES: FunctionId = FunctionId(20);
const FX: FunctionId = FunctionId(40);
const SCENE: FunctionId = FunctionId(1);
/// The button under test.
const BTN: WidgetId = WidgetId(1);
/// A pause button on the same function, to pause it from the test.
const PAUSE: WidgetId = WidgetId(2);
/// Another button, on another function.
const OTHER: WidgetId = WidgetId(3);
const MS: u64 = 1000;

fn button(id: WidgetId, action: ButtonAction, function: FunctionId) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Button { action },
        props: WidgetProps::default(),
        function: Some(function),
        children: Vec::new(),
    }
}

fn console(action: ButtonAction, function: FunctionId) -> VirtualConsole {
    VirtualConsole {
        widgets: vec![
            button(BTN, action, function),
            button(PAUSE, ButtonAction::Pause, function),
        ],
    }
}

fn step(scene: u32) -> ChaserStep {
    ChaserStep {
        scene: FunctionId(scene),
        hold: None,
        fade: None,
    }
}

fn function(id: FunctionId, name: &str, kind: FunctionKind) -> Function {
    Function {
        id,
        folder: None,
        name: name.into(),
        kind,
    }
}

fn chase_effect(period: TimeValue, run_mode: RunMode) -> FunctionKind {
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
        },
        period,
        direction: Direction::Forward,
        axis: MatrixAxis::Horizontal,
        controls: MatrixControls::Color,
        run_mode,
        fade_in: TimeValue::ZERO,
        fade_out: TimeValue::ZERO,
    })
}

fn cue(number: f32, target: Target) -> Cue {
    Cue {
        number,
        name: format!("cue {number}"),
        values: vec![explicit(target, intensity(1.0))],
        timing: Timing {
            delay: TimeValue::ZERO,
            fade_in: TimeValue::ZERO,
            fade_out: TimeValue::ZERO,
        },
        follow: CueFollow::Manual,
        move_in_black: None,
    }
}

/// Three scenes (DIM1, DIM2, the RGB par's red), a chaser over them with
/// 500 ms steps (1 beat at 120 BPM), a cue list of the same three, a matrix
/// chase over the four pixels of the bar taking 4 s, and a button with
/// `action` on `target`.
fn rig(run_mode: RunMode, action: ButtonAction, target: FunctionId) -> Engine {
    let mut e = engine(test_show());
    let targets = [(1, fixture(DIM1)), (2, fixture(DIM2)), (3, fixture(RGB))];
    for (id, t) in targets {
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: scene(id, vec![explicit(t, intensity(1.0))], 0),
            },
        );
    }
    let chaser = FunctionKind::Chaser(Chaser {
        steps: vec![step(1), step(2), step(3)],
        hold: TimeValue::Beats(1.0),
        fade: TimeValue::ZERO,
        direction: Direction::Forward,
        run_mode,
        ..Default::default()
    });
    let cues = FunctionKind::CueList(CueList {
        cues: targets.iter().map(|(n, t)| cue(*n as f32, *t)).collect(),
        move_in_black: false,
    });
    for f in [
        function(CHASE, "chase", chaser),
        function(CUES, "cues", cues),
        function(FX, "pixels", chase_effect(TimeValue::Ms(4000), run_mode)),
    ] {
        ok(&mut e, 0, Command::SetFunction { function: f });
    }
    ok(&mut e, 0, Command::SetBpm { bpm: 120.0 });
    set_console(&mut e, action, target);
    e
}

fn set_console(e: &mut Engine, action: ButtonAction, target: FunctionId) {
    ok(
        e,
        0,
        Command::SetVirtualConsole {
            console: console(action, target),
        },
    );
}

/// Gives the chaser of the rig its own hold and crossfade.
fn set_chaser(e: &mut Engine, hold: TimeValue, fade: TimeValue) {
    let chaser = FunctionKind::Chaser(Chaser {
        steps: vec![step(1), step(2), step(3)],
        hold,
        fade,
        direction: Direction::Forward,
        run_mode: RunMode::Loop,
        ..Default::default()
    });
    ok(
        e,
        0,
        Command::SetFunction {
            function: function(CHASE, "chase", chaser),
        },
    );
}

fn press_widget(e: &mut Engine, id: WidgetId, now: u64) {
    ok(e, now, Command::WidgetPress { id });
    ok(e, now, Command::WidgetRelease { id });
}

fn press(e: &mut Engine, now: u64) {
    press_widget(e, BTN, now);
}

fn pause(e: &mut Engine, now: u64) {
    press_widget(e, PAUSE, now);
}

fn position(e: &Engine, f: FunctionId) -> Option<u32> {
    e.snapshot()
        .state
        .active
        .iter()
        .find(|a| a.id == f)
        .and_then(|a| a.position)
}

fn is_running(e: &Engine, f: FunctionId) -> bool {
    e.snapshot().state.active.iter().any(|a| a.id == f)
}

/// The pixel of the bar the chase is on (a pixel is three channels from 100).
fn pixel(e: &Engine) -> Option<usize> {
    (0..4).find(|h| dmx(e, 100 + 3 * h) == 255)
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

// ---- Restart ----

#[test]
fn restart_sends_a_chaser_back_to_its_first_step() {
    let mut e = rig(RunMode::Loop, ButtonAction::Restart, CHASE);
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    // A tick makes one step at most: tick as the engine does.
    for t in (1..=120).map(|n| n * 10 * MS) {
        e.tick(t);
    }
    assert_eq!(position(&e, CHASE), Some(2));
    press(&mut e, 1_200 * MS);
    e.tick(1_210 * MS);
    assert_eq!(position(&e, CHASE), Some(0));
    assert_eq!(dmx(&e, 1), 255);
    // Its hold counts from the nearest beat (2, at 1 s): it ends on beat 3.
    e.tick(1_490 * MS);
    assert_eq!(position(&e, CHASE), Some(0));
    e.tick(1_500 * MS);
    assert_eq!(position(&e, CHASE), Some(1));
}

#[test]
fn restart_starts_a_function_that_is_stopped() {
    let mut e = rig(RunMode::Loop, ButtonAction::Restart, CHASE);
    assert!(!is_running(&e, CHASE));
    press(&mut e, 0);
    e.tick(10 * MS);
    assert_eq!(position(&e, CHASE), Some(0));
}

#[test]
fn restart_begins_an_effect_cycle_again() {
    let mut e = rig(RunMode::Loop, ButtonAction::Restart, FX);
    ok(&mut e, 0, Command::StartFunction { id: FX });
    e.tick(2_500 * MS);
    assert_eq!(pixel(&e), Some(2));
    press(&mut e, 2_500 * MS);
    e.tick(2_510 * MS);
    assert_eq!(pixel(&e), Some(0), "the cycle begins again");
    e.tick(3_600 * MS);
    assert_eq!(pixel(&e), Some(1));
}

#[test]
fn restart_plays_a_single_shot_that_has_not_ended_again() {
    let mut e = rig(RunMode::SingleShot, ButtonAction::Restart, FX);
    ok(&mut e, 0, Command::StartFunction { id: FX });
    e.tick(3_500 * MS);
    assert!(is_running(&e, FX));
    press(&mut e, 3_500 * MS);
    // Past the end of the first shot, the restarted one is not over.
    e.tick(5_000 * MS);
    assert!(is_running(&e, FX));
    assert_eq!(pixel(&e), Some(1));
}

#[test]
fn restart_keeps_the_level_of_the_function() {
    let mut e = rig(RunMode::Loop, ButtonAction::Restart, CHASE);
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    ok(
        &mut e,
        0,
        Command::SetFunctionLevel {
            id: CHASE,
            level: 0.5,
        },
    );
    e.tick(100 * MS);
    let before = dmx(&e, 1);
    assert!((126..=129).contains(&before), "{before}");
    press(&mut e, 100 * MS);
    e.tick(110 * MS);
    assert_eq!(dmx(&e, 1), before);
}

#[test]
fn restart_of_a_paused_function_plays_it_from_the_start() {
    let mut e = rig(RunMode::Loop, ButtonAction::Restart, CHASE);
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(700 * MS);
    pause(&mut e, 700 * MS);
    e.tick(1_000 * MS);
    press(&mut e, 1_000 * MS);
    e.tick(1_100 * MS);
    assert_eq!(position(&e, CHASE), Some(0));
    e.tick(1_600 * MS);
    assert_eq!(position(&e, CHASE), Some(1), "and it runs");
    assert_eq!(light(&e, PAUSE), WidgetLight::Off);
}

#[test]
fn restart_of_a_paused_chaser_that_fades_leaves_nothing_of_the_old_one() {
    let mut e = rig(RunMode::Loop, ButtonAction::Restart, CHASE);
    set_chaser(&mut e, TimeValue::Ms(60_000), TimeValue::Ms(2_000));
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(1_000 * MS);
    pause(&mut e, 1_000 * MS);
    press(&mut e, 2_000 * MS);
    e.tick(2_010 * MS);
    assert_eq!(light(&e, PAUSE), WidgetLight::Off);
    ok(&mut e, 3_000 * MS, Command::StopFunction { id: CHASE });
    e.tick(10_000 * MS);
    assert_eq!(dmx(&e, 1), 0, "the paused copy faded out too");
    assert!(!is_running(&e, CHASE));
}

// ---- Pause ----

#[test]
fn pausing_a_chaser_holds_its_step_and_the_time_left_of_it() {
    let mut e = rig(RunMode::Loop, ButtonAction::Pause, CHASE);
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(300 * MS);
    press(&mut e, 300 * MS);
    e.tick(10_000 * MS);
    assert_eq!(position(&e, CHASE), Some(0), "frozen on the step");
    press(&mut e, 10_000 * MS);
    // 200 ms of the hold were left: not due 100 ms after, due 250 ms after.
    e.tick(10_100 * MS);
    assert_eq!(position(&e, CHASE), Some(0));
    e.tick(10_250 * MS);
    assert_eq!(position(&e, CHASE), Some(1));
}

#[test]
fn pausing_a_chaser_with_a_hold_in_milliseconds_holds_the_time_left_too() {
    let mut e = rig(RunMode::Loop, ButtonAction::Pause, CHASE);
    let chaser = FunctionKind::Chaser(Chaser {
        steps: vec![step(1), step(2), step(3)],
        hold: TimeValue::Ms(500),
        fade: TimeValue::ZERO,
        direction: Direction::Forward,
        run_mode: RunMode::Loop,
        ..Default::default()
    });
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: function(CHASE, "chase", chaser),
        },
    );
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(300 * MS);
    press(&mut e, 300 * MS);
    e.tick(10_000 * MS);
    press(&mut e, 10_000 * MS);
    e.tick(10_100 * MS);
    assert_eq!(position(&e, CHASE), Some(0));
    e.tick(10_250 * MS);
    assert_eq!(position(&e, CHASE), Some(1));
}

#[test]
fn pausing_an_effect_holds_its_phase_and_goes_on_from_it() {
    let mut e = rig(RunMode::Loop, ButtonAction::Pause, FX);
    ok(&mut e, 0, Command::StartFunction { id: FX });
    e.tick(1_500 * MS);
    assert_eq!(pixel(&e), Some(1));
    press(&mut e, 1_500 * MS);
    e.tick(20_000 * MS);
    assert_eq!(pixel(&e), Some(1), "frozen");
    press(&mut e, 20_000 * MS);
    e.tick(20_400 * MS);
    assert_eq!(pixel(&e), Some(1), "0.9 s into the pixel, not a jump");
    e.tick(20_600 * MS);
    assert_eq!(pixel(&e), Some(2), "a second per pixel from where it was");
}

#[test]
fn pausing_an_effect_in_beats_goes_on_from_its_phase_not_from_the_beat_grid() {
    let mut e = rig(RunMode::Loop, ButtonAction::Pause, FX);
    // The cycle takes 8 beats = 4 s at 120 BPM.
    let f = function(
        FX,
        "pixels",
        chase_effect(TimeValue::Beats(8.0), RunMode::Loop),
    );
    ok(&mut e, 0, Command::SetFunction { function: f });
    ok(&mut e, 0, Command::StartFunction { id: FX });
    e.tick(1_500 * MS);
    assert_eq!(pixel(&e), Some(1));
    press(&mut e, 1_500 * MS);
    e.tick(20_000 * MS);
    assert_eq!(pixel(&e), Some(1));
    press(&mut e, 20_000 * MS);
    e.tick(20_400 * MS);
    assert_eq!(pixel(&e), Some(1));
    e.tick(20_600 * MS);
    assert_eq!(pixel(&e), Some(2));
}

#[test]
fn a_tempo_change_while_paused_does_not_move_a_beat_locked_effect() {
    let mut e = rig(RunMode::Loop, ButtonAction::Pause, FX);
    // 8 beats a cycle: 2 beats a pixel.
    let f = function(
        FX,
        "pixels",
        chase_effect(TimeValue::Beats(8.0), RunMode::Loop),
    );
    ok(&mut e, 0, Command::SetFunction { function: f });
    ok(&mut e, 0, Command::StartFunction { id: FX });
    e.tick(1_500 * MS);
    assert_eq!(pixel(&e), Some(1), "beat 3");
    press(&mut e, 1_500 * MS);
    ok(&mut e, 10_000 * MS, Command::SetBpm { bpm: 60.0 });
    e.tick(15_000 * MS);
    assert_eq!(pixel(&e), Some(1), "frozen through the change of tempo");
    press(&mut e, 20_000 * MS);
    // One beat of the pixel was left: a second at 60 BPM.
    e.tick(20_500 * MS);
    assert_eq!(pixel(&e), Some(1));
    e.tick(21_500 * MS);
    assert_eq!(pixel(&e), Some(2));
}

#[test]
fn a_tempo_change_while_paused_does_not_count_in_a_hold_in_beats() {
    let mut e = rig(RunMode::Loop, ButtonAction::Pause, CHASE);
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(300 * MS);
    press(&mut e, 300 * MS);
    ok(&mut e, 5_000 * MS, Command::SetBpm { bpm: 60.0 });
    e.tick(8_000 * MS);
    press(&mut e, 10_000 * MS);
    // 0.4 beat of the hold was left: 400 ms at 60 BPM.
    e.tick(10_300 * MS);
    assert_eq!(position(&e, CHASE), Some(0));
    e.tick(10_450 * MS);
    assert_eq!(position(&e, CHASE), Some(1));
}

#[test]
fn stopping_a_paused_chaser_fades_it_out_from_where_it_is_frozen() {
    let mut e = rig(RunMode::Loop, ButtonAction::Pause, CHASE);
    set_chaser(&mut e, TimeValue::Ms(60_000), TimeValue::Ms(2_000));
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(1_000 * MS);
    let frozen = dmx(&e, 1);
    assert!((120..=135).contains(&frozen), "{frozen}");
    press(&mut e, 1_000 * MS);
    e.tick(5_000 * MS);
    assert_eq!(dmx(&e, 1), frozen);
    ok(&mut e, 5_000 * MS, Command::StopFunction { id: CHASE });
    e.tick(5_010 * MS);
    let d = dmx(&e, 1);
    assert!(d <= frozen && d + 5 >= frozen, "{d}: not from {frozen}");
    e.tick(8_000 * MS);
    assert_eq!(dmx(&e, 1), 0);
    assert!(!is_running(&e, CHASE));
}

#[test]
fn next_on_a_paused_chaser_fades_the_step_it_leaves_from_where_it_was_frozen() {
    let mut e = rig(RunMode::Loop, ButtonAction::Next, CHASE);
    set_chaser(&mut e, TimeValue::Ms(60_000), TimeValue::Ms(4_000));
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(1_000 * MS);
    let frozen = dmx(&e, 1);
    assert!((60..=68).contains(&frozen), "{frozen}");
    pause(&mut e, 1_000 * MS);
    e.tick(10_000 * MS);
    assert_eq!(dmx(&e, 1), frozen);
    press(&mut e, 10_000 * MS);
    e.tick(10_010 * MS);
    let d = dmx(&e, 1);
    assert!(
        d <= frozen,
        "{d}: the step it leaves jumped up from {frozen}"
    );
}

#[test]
fn pausing_a_single_shot_effect_does_not_end_it() {
    let mut e = rig(RunMode::SingleShot, ButtonAction::Pause, FX);
    ok(&mut e, 0, Command::StartFunction { id: FX });
    e.tick(1_500 * MS);
    press(&mut e, 1_500 * MS);
    e.tick(30_000 * MS);
    assert!(is_running(&e, FX), "it is paused, not over");
    press(&mut e, 30_000 * MS);
    e.tick(31_000 * MS);
    assert!(is_running(&e, FX), "its cycle was not done");
    e.tick(33_000 * MS);
    assert!(!is_running(&e, FX), "it ends when the rest has played");
}

#[test]
fn pausing_a_function_that_is_not_running_is_an_error() {
    let mut e = rig(RunMode::Loop, ButtonAction::Pause, CHASE);
    err(&mut e, 0, Command::WidgetPress { id: BTN });
}

#[test]
fn the_pause_button_is_lit_as_paused_while_the_function_is() {
    let mut e = rig(RunMode::Loop, ButtonAction::Pause, CHASE);
    assert_eq!(light(&e, BTN), WidgetLight::Off);
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(10 * MS);
    assert_eq!(light(&e, BTN), WidgetLight::Off, "running: not paused");
    press(&mut e, 20 * MS);
    e.tick(30 * MS);
    assert_eq!(light(&e, BTN), WidgetLight::Paused);
    press(&mut e, 40 * MS);
    e.tick(50 * MS);
    assert_eq!(light(&e, BTN), WidgetLight::Off);
}

#[test]
fn restart_next_and_previous_are_never_lit() {
    for action in [
        ButtonAction::Restart,
        ButtonAction::Next,
        ButtonAction::Previous,
    ] {
        let mut e = rig(RunMode::Loop, action, CHASE);
        ok(&mut e, 0, Command::StartFunction { id: CHASE });
        e.tick(10 * MS);
        assert_eq!(light(&e, BTN), WidgetLight::Off, "{action:?}");
    }
}

// ---- Next and Previous ----

#[test]
fn next_and_previous_move_a_chaser_one_step_and_wrap_when_it_loops() {
    let mut e = rig(RunMode::Loop, ButtonAction::Next, CHASE);
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(10 * MS);
    for (n, want) in [(1, 1), (2, 2), (3, 0)] {
        press(&mut e, 20 * n * MS);
        e.tick((20 * n + 5) * MS);
        assert_eq!(position(&e, CHASE), Some(want));
    }
    set_console(&mut e, ButtonAction::Previous, CHASE);
    press(&mut e, 100 * MS);
    e.tick(105 * MS);
    assert_eq!(position(&e, CHASE), Some(2), "back from the first wraps");
    press(&mut e, 110 * MS);
    e.tick(115 * MS);
    assert_eq!(position(&e, CHASE), Some(1));
}

#[test]
fn a_chaser_that_does_not_loop_stays_on_its_first_and_last_step() {
    for mode in [RunMode::SingleShot, RunMode::PingPong] {
        let mut e = rig(mode, ButtonAction::Previous, CHASE);
        ok(&mut e, 0, Command::StartFunction { id: CHASE });
        e.tick(10 * MS);
        press(&mut e, 20 * MS);
        e.tick(30 * MS);
        assert_eq!(position(&e, CHASE), Some(0), "{mode:?}");
        set_console(&mut e, ButtonAction::Next, CHASE);
        for _ in 0..4 {
            press(&mut e, 40 * MS);
        }
        e.tick(50 * MS);
        assert_eq!(position(&e, CHASE), Some(2), "{mode:?}");
        assert!(is_running(&e, CHASE), "{mode:?}: it is not over");
    }
}

#[test]
fn a_step_gone_to_counts_its_hold_from_the_nearest_beat() {
    let mut e = rig(RunMode::Loop, ButtonAction::Next, CHASE);
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(300 * MS);
    press(&mut e, 300 * MS);
    // 0.6 beats in: its beat counts from beat 1, so it ends on beat 2.
    e.tick(990 * MS);
    assert_eq!(position(&e, CHASE), Some(1), "a beat from beat 1");
    e.tick(1_000 * MS);
    assert_eq!(position(&e, CHASE), Some(2));
}

#[test]
fn next_on_a_paused_chaser_plays_it_from_that_step() {
    let mut e = rig(RunMode::Loop, ButtonAction::Next, CHASE);
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(100 * MS);
    pause(&mut e, 100 * MS);
    e.tick(5_000 * MS);
    press(&mut e, 5_000 * MS);
    e.tick(5_100 * MS);
    assert_eq!(position(&e, CHASE), Some(1));
    e.tick(5_600 * MS);
    assert_eq!(position(&e, CHASE), Some(2), "it is running again");
}

#[test]
fn next_starts_a_chaser_that_is_stopped() {
    let mut e = rig(RunMode::Loop, ButtonAction::Next, CHASE);
    press(&mut e, 0);
    e.tick(10 * MS);
    assert_eq!(position(&e, CHASE), Some(0));
}

#[test]
fn previous_on_a_function_that_is_not_running_is_an_error() {
    let mut e = rig(RunMode::Loop, ButtonAction::Previous, CHASE);
    err(&mut e, 0, Command::WidgetPress { id: BTN });
}

#[test]
fn next_and_previous_on_something_that_has_no_steps_are_errors() {
    for action in [ButtonAction::Next, ButtonAction::Previous] {
        for f in [SCENE, FX] {
            let mut e = rig(RunMode::Loop, action, f);
            ok(&mut e, 0, Command::StartFunction { id: f });
            err(&mut e, 10, Command::WidgetPress { id: BTN });
        }
    }
}

#[test]
fn next_and_previous_move_a_cue_list_like_go_and_back() {
    let mut e = rig(RunMode::Loop, ButtonAction::Next, CUES);
    // Next on a stopped list starts it, on its first cue.
    press(&mut e, 0);
    e.tick(10 * MS);
    assert_eq!(position(&e, CUES), Some(0));
    assert_eq!(dmx(&e, 1), 255);
    press(&mut e, 20 * MS);
    e.tick(30 * MS);
    assert_eq!(position(&e, CUES), Some(1));
    assert_eq!(dmx(&e, 2), 255);
    set_console(&mut e, ButtonAction::Previous, CUES);
    press(&mut e, 40 * MS);
    e.tick(50 * MS);
    assert_eq!(position(&e, CUES), Some(0));
    press(&mut e, 60 * MS);
    e.tick(70 * MS);
    assert_eq!(position(&e, CUES), Some(0), "the first cue stays");
}

#[test]
fn next_in_a_solo_frame_stops_the_other_children_when_it_starts_its_function() {
    let mut e = rig(RunMode::Loop, ButtonAction::Next, CHASE);
    let solo = Widget {
        id: WidgetId(9),
        kind: WidgetKind::SoloFrame {
            pages: 1,
            circular: false,
            page_names: Vec::new(),
        },
        props: WidgetProps::default(),
        function: None,
        children: vec![
            button(OTHER, ButtonAction::Toggle, FX),
            button(BTN, ButtonAction::Next, CHASE),
        ],
    };
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![solo],
            },
        },
    );
    press_widget(&mut e, OTHER, 0);
    e.tick(10 * MS);
    assert!(is_running(&e, FX));
    press(&mut e, 20 * MS);
    e.tick(30 * MS);
    assert_eq!(position(&e, CHASE), Some(0));
    assert!(
        !is_running(&e, FX),
        "a solo frame plays one child at a time"
    );
}

#[test]
fn next_on_a_paused_chaser_on_its_last_step_resumes_it() {
    let mut e = rig(RunMode::SingleShot, ButtonAction::Next, CHASE);
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    press(&mut e, 10 * MS);
    press(&mut e, 20 * MS);
    e.tick(30 * MS);
    assert_eq!(position(&e, CHASE), Some(2));
    pause(&mut e, 100 * MS);
    e.tick(5_000 * MS);
    assert_eq!(light(&e, PAUSE), WidgetLight::Paused);
    press(&mut e, 5_000 * MS);
    e.tick(5_010 * MS);
    assert_eq!(light(&e, PAUSE), WidgetLight::Off, "it runs again");
    assert_eq!(position(&e, CHASE), Some(2));
    // 420 ms of the hold were left, then the single shot is over.
    e.tick(5_400 * MS);
    assert!(is_running(&e, CHASE));
    e.tick(5_450 * MS);
    assert!(!is_running(&e, CHASE));
}

#[test]
fn previous_on_a_paused_chaser_on_its_first_step_resumes_it() {
    let mut e = rig(RunMode::SingleShot, ButtonAction::Previous, CHASE);
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(100 * MS);
    pause(&mut e, 100 * MS);
    e.tick(5_000 * MS);
    press(&mut e, 5_000 * MS);
    e.tick(5_010 * MS);
    assert_eq!(light(&e, PAUSE), WidgetLight::Off, "it runs again");
    assert_eq!(position(&e, CHASE), Some(0));
    // 400 ms of the hold were left.
    e.tick(5_450 * MS);
    assert_eq!(position(&e, CHASE), Some(1));
}

#[test]
fn next_after_the_last_cue_stays_on_it() {
    let mut e = rig(RunMode::Loop, ButtonAction::Next, CUES);
    for n in 0..6 {
        press(&mut e, n * 10 * MS);
    }
    e.tick(100 * MS);
    assert_eq!(position(&e, CUES), Some(2));
    assert!(is_running(&e, CUES));
}

/// Gives the chaser of the rig an advance mode, with 1 beat holds and a
/// 100 ms crossfade.
fn set_advance(e: &mut Engine, advance: klight_model::function::ChaserAdvance) {
    let chaser = FunctionKind::Chaser(Chaser {
        steps: vec![step(1), step(2), step(3)],
        hold: TimeValue::Beats(1.0),
        fade: TimeValue::Ms(100),
        advance,
        ..Default::default()
    });
    ok(
        e,
        0,
        Command::SetFunction {
            function: function(CHASE, "chase", chaser),
        },
    );
}

#[test]
fn a_chaser_by_hand_stays_on_its_step_until_next() {
    use klight_model::function::ChaserAdvance;
    let mut e = rig(RunMode::Loop, ButtonAction::Next, CHASE);
    set_advance(&mut e, ChaserAdvance::Manual);
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(10 * MS);
    // Many holds (500 ms) go by: it does not move.
    e.tick(30_000 * MS);
    assert_eq!(position(&e, CHASE), Some(0));
    assert_eq!(dmx(&e, 1), 255);
    press(&mut e, 30_000 * MS);
    e.tick(30_010 * MS);
    assert_eq!(position(&e, CHASE), Some(1));
    // The crossfade still runs: halfway, the old step is half out.
    e.tick(30_060 * MS);
    assert!(dmx(&e, 1) > 0 && dmx(&e, 1) < 255, "{}", dmx(&e, 1));
    e.tick(30_400 * MS);
    assert_eq!((dmx(&e, 1), dmx(&e, 2)), (0, 255));
    e.tick(90_000 * MS);
    assert_eq!(position(&e, CHASE), Some(1), "still by hand");
}

#[test]
fn a_chaser_without_advance_in_the_file_is_timed() {
    use klight_model::function::ChaserAdvance;
    let c: Chaser = serde_json::from_str(r#"{"steps":[],"hold":{"ms":500}}"#).unwrap();
    assert_eq!(c.advance, ChaserAdvance::Timed);
}
