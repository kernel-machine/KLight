//! Next, Previous and go to step of a chaser that changes on the beat wait for
//! the next multiple of its `quantize` beats of the show (SPEC §7.5, §8.4).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::function::ChaserAdvance;
use klight_model::vc::{
    widget_light, ButtonAction, VirtualConsole, Widget, WidgetKind, WidgetLight, WidgetProps,
};
use klight_model::*;

const CHASE: FunctionId = FunctionId(10);
const NEXT: WidgetId = WidgetId(1);
const PREV: WidgetId = WidgetId(2);
const PAUSE: WidgetId = WidgetId(3);
const MS: u64 = 1000;

fn button(id: WidgetId, action: ButtonAction) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Button { action },
        props: WidgetProps::default(),
        function: Some(CHASE),
        children: Vec::new(),
    }
}

fn chaser(quantize: Option<f32>, advance: ChaserAdvance, shuffle: bool) -> Function {
    Function {
        id: CHASE,
        folder: None,
        name: "chase".into(),
        kind: FunctionKind::Chaser(Chaser {
            steps: (0..4)
                .map(|i| ChaserStep {
                    scene: FunctionId(1 + i % 3),
                    hold: None,
                    fade: None,
                })
                .collect(),
            hold: TimeValue::Beats(1.0),
            advance,
            shuffle,
            quantize,
            ..Default::default()
        }),
    }
}

/// A manual chaser of four steps that changes every 4 beats (a bar), at
/// 120 BPM: a bar is 2 s.
fn rig(quantize: Option<f32>) -> Engine {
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
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: chaser(quantize, ChaserAdvance::Manual, false),
        },
    );
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![button(PAUSE, ButtonAction::Pause)],
            },
        },
    );
    ok(&mut e, 0, Command::SetBpm { bpm: 120.0 });
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(10 * MS);
    e
}

/// Next (`NEXT`) or Previous (`PREV`), or the pause button.
fn press(e: &mut Engine, id: WidgetId, now: u64) {
    if id == PAUSE {
        ok(e, now, Command::WidgetPress { id });
        ok(e, now, Command::WidgetRelease { id });
    } else {
        let forward = id == NEXT;
        ok(e, now, Command::StepFunction { id: CHASE, forward });
    }
}

fn position(e: &Engine) -> u32 {
    e.snapshot()
        .state
        .active
        .iter()
        .find(|a| a.id == CHASE)
        .and_then(|a| a.position)
        .unwrap()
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
fn next_waits_for_the_next_bar() {
    let mut e = rig(Some(4.0));
    // 650 ms is 1.3 beats.
    press(&mut e, NEXT, 650 * MS);
    e.tick(660 * MS);
    assert_eq!(position(&e), 0, "armed, not done");
    assert!(e.snapshot().state.active.iter().any(|a| a.pending));
    e.tick(1_990 * MS);
    assert_eq!(position(&e), 0);
    e.tick(2_000 * MS);
    assert_eq!(position(&e), 1, "on the bar");
    assert!(e.snapshot().state.active.iter().all(|a| !a.pending));
    // Nothing is left armed.
    e.tick(9_000 * MS);
    assert_eq!(position(&e), 1);
}

#[test]
fn a_press_on_the_boundary_waits_for_the_next_one() {
    let mut e = rig(Some(4.0));
    press(&mut e, NEXT, 2_000 * MS);
    e.tick(2_010 * MS);
    assert_eq!(position(&e), 0);
    e.tick(3_990 * MS);
    assert_eq!(position(&e), 0);
    e.tick(4_000 * MS);
    assert_eq!(position(&e), 1);
}

#[test]
fn presses_add_up_and_previous_cancels_next() {
    let mut e = rig(Some(4.0));
    press(&mut e, NEXT, 300 * MS);
    press(&mut e, NEXT, 500 * MS);
    e.tick(2_000 * MS);
    assert_eq!(position(&e), 2, "two steps at the bar");

    press(&mut e, NEXT, 2_100 * MS);
    press(&mut e, PREV, 2_200 * MS);
    e.tick(3_990 * MS);
    e.tick(4_000 * MS);
    assert_eq!(position(&e), 2, "Next then Previous change nothing");
}

#[test]
fn previous_waits_too_and_wraps() {
    let mut e = rig(Some(4.0));
    press(&mut e, PREV, 300 * MS);
    e.tick(1_999 * MS);
    assert_eq!(position(&e), 0);
    e.tick(2_000 * MS);
    assert_eq!(position(&e), 3);
}

#[test]
fn going_to_a_step_waits_and_a_later_next_moves_from_it() {
    let mut e = rig(Some(4.0));
    ok(
        &mut e,
        300 * MS,
        Command::ChaserGoTo {
            id: CHASE,
            index: 1,
        },
    );
    press(&mut e, NEXT, 400 * MS);
    e.tick(1_999 * MS);
    assert_eq!(position(&e), 0);
    e.tick(2_000 * MS);
    assert_eq!(position(&e), 2, "the step gone to, plus one");

    ok(
        &mut e,
        2_100 * MS,
        Command::ChaserGoTo {
            id: CHASE,
            index: 0,
        },
    );
    ok(
        &mut e,
        2_200 * MS,
        Command::ChaserGoTo {
            id: CHASE,
            index: 3,
        },
    );
    e.tick(4_000 * MS);
    assert_eq!(position(&e), 3, "the last go to wins");
}

#[test]
fn a_step_that_does_not_exist_is_refused_at_once() {
    let mut e = rig(Some(4.0));
    let refused = err(
        &mut e,
        300 * MS,
        Command::ChaserGoTo {
            id: CHASE,
            index: 9,
        },
    );
    assert!(
        matches!(refused, CommandError::NotFound { .. }),
        "{refused:?}"
    );
    e.tick(10_000 * MS);
    assert_eq!(position(&e), 0);
}

#[test]
fn a_go_to_a_step_removed_while_armed_is_dropped() {
    let mut e = rig(Some(4.0));
    ok(
        &mut e,
        300 * MS,
        Command::ChaserGoTo {
            id: CHASE,
            index: 3,
        },
    );
    // The chaser loses its last two steps before the bar.
    let mut shorter = chaser(Some(4.0), ChaserAdvance::Manual, false);
    if let FunctionKind::Chaser(c) = &mut shorter.kind {
        c.steps.truncate(2);
    }
    ok(&mut e, 500 * MS, Command::SetFunction { function: shorter });
    e.tick(2_000 * MS);
    assert_eq!(position(&e), 0, "it stays on a step that exists");
    assert!(!e.snapshot().state.active[0].pending);
    press(&mut e, NEXT, 2_100 * MS);
    e.tick(4_000 * MS);
    assert_eq!(position(&e), 1);
}

#[test]
fn a_tempo_change_while_armed_still_lands_on_the_beat_of_the_show() {
    let mut e = rig(Some(4.0));
    press(&mut e, NEXT, 650 * MS);
    // At 240 BPM a beat is 250 ms: beat 4 is 2.7 beats (675 ms) after 650 ms.
    ok(&mut e, 650 * MS, Command::SetBpm { bpm: 240.0 });
    e.tick(1_300 * MS);
    assert_eq!(position(&e), 0);
    e.tick(1_340 * MS);
    assert_eq!(position(&e), 1);
}

#[test]
fn a_chaser_at_double_speed_still_follows_the_beats_of_the_show() {
    let mut e = rig(Some(4.0));
    ok(
        &mut e,
        100 * MS,
        Command::SetFunctionSpeed {
            id: CHASE,
            speed: 2.0,
        },
    );
    press(&mut e, NEXT, 650 * MS);
    e.tick(1_990 * MS);
    assert_eq!(position(&e), 0);
    e.tick(2_000 * MS);
    assert_eq!(position(&e), 1);
}

#[test]
fn an_armed_change_resumes_a_paused_chaser() {
    let mut e = rig(Some(4.0));
    press(&mut e, PAUSE, 100 * MS);
    e.tick(200 * MS);
    assert_eq!(light(&e, PAUSE), WidgetLight::Paused);
    press(&mut e, NEXT, 650 * MS);
    e.tick(1_990 * MS);
    assert_eq!(position(&e), 0);
    e.tick(2_000 * MS);
    assert_eq!(position(&e), 1);
    assert_eq!(light(&e, PAUSE), WidgetLight::Off, "it went on");
}

#[test]
fn without_quantize_a_press_acts_at_once() {
    let mut e = rig(None);
    press(&mut e, NEXT, 650 * MS);
    e.tick(660 * MS);
    assert_eq!(position(&e), 1);
}

#[test]
fn next_on_a_stopped_chaser_starts_it_at_once() {
    let mut e = rig(Some(4.0));
    ok(&mut e, 100 * MS, Command::StopFunction { id: CHASE });
    e.tick(5_000 * MS);
    press(&mut e, NEXT, 5_100 * MS);
    e.tick(5_110 * MS);
    assert_eq!(position(&e), 0, "running again, not armed");
    assert!(e.snapshot().state.active.iter().all(|a| !a.pending));
    ok(&mut e, 5_200 * MS, Command::StopFunction { id: CHASE });
    e.tick(8_000 * MS);
    ok(
        &mut e,
        8_100 * MS,
        Command::ChaserGoTo {
            id: CHASE,
            index: 2,
        },
    );
    e.tick(8_110 * MS);
    assert_eq!(position(&e), 2, "a go to starts a stopped chaser there");
}

#[test]
fn stopping_the_chaser_drops_the_armed_change() {
    let mut e = rig(Some(4.0));
    press(&mut e, NEXT, 650 * MS);
    ok(&mut e, 700 * MS, Command::StopFunction { id: CHASE });
    e.tick(5_000 * MS);
    ok(&mut e, 5_100 * MS, Command::StartFunction { id: CHASE });
    e.tick(9_000 * MS);
    assert_eq!(position(&e), 0);
}

#[test]
fn a_quantize_of_zero_or_not_a_number_is_refused() {
    let mut e = rig(None);
    for q in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let refused = err(
            &mut e,
            0,
            Command::SetFunction {
                function: chaser(Some(q), ChaserAdvance::Manual, false),
            },
        );
        assert!(
            matches!(refused, CommandError::InvalidValue { .. }),
            "{q}: {refused:?}"
        );
    }
}

#[test]
fn shuffled_and_armed_the_presses_land_on_the_bar() {
    let mut e = rig(Some(4.0));
    ok(&mut e, 11 * MS, Command::StopFunction { id: CHASE });
    e.tick(12 * MS);
    ok(
        &mut e,
        13 * MS,
        Command::SetFunction {
            function: chaser(Some(4.0), ChaserAdvance::Manual, true),
        },
    );
    ok(&mut e, 14 * MS, Command::StartFunction { id: CHASE });
    e.tick(15 * MS);
    let mut seen = vec![position(&e)];
    for bar in 1..=12u64 {
        let bar_start = bar * 2_000 * MS;
        press(&mut e, NEXT, bar_start - 700 * MS);
        e.tick(bar_start - 10 * MS);
        assert_eq!(*seen.last().unwrap(), position(&e), "not before the bar");
        e.tick(bar_start);
        seen.push(position(&e));
    }
    assert!(seen.windows(2).all(|w| w[0] != w[1]), "{seen:?}");
    let mut first_pass = seen[..4].to_vec();
    first_pass.sort_unstable();
    assert_eq!(first_pass, vec![0, 1, 2, 3], "{seen:?}");
}
