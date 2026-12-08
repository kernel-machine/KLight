//! A chaser whose steps are chasers: the container of a DJ set (SPEC §7.5).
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
use klight_model::vc::{ButtonAction, VirtualConsole, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const BOX: FunctionId = FunctionId(30);
const A: FunctionId = FunctionId(31);
const B: FunctionId = FunctionId(32);
const NEXT: WidgetId = WidgetId(1);
const MS: u64 = 1000;

fn step(id: FunctionId) -> ChaserStep {
    ChaserStep {
        scene: id,
        hold: None,
        fade: None,
    }
}

fn chaser(
    id: FunctionId,
    steps: &[FunctionId],
    hold: TimeValue,
    f: impl FnOnce(&mut Chaser),
) -> Function {
    let mut c = Chaser {
        steps: steps.iter().copied().map(step).collect(),
        hold,
        ..Default::default()
    };
    f(&mut c);
    Function {
        id,
        folder: None,
        name: format!("chaser {}", id.0),
        kind: FunctionKind::Chaser(c),
    }
}

/// Scenes 1..3 on DIM1, DIM2, RGB; chaser A: scenes 1, 2, 3 at 1 beat
/// (500 ms at 120 BPM); chaser B: scenes 2, 3; the container: A, B by hand
/// with a 200 ms fade. A Next button on the container.
fn rig(container: impl FnOnce(&mut Chaser)) -> Engine {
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
    let s = |n| FunctionId(n);
    for f in [
        chaser(A, &[s(1), s(2), s(3)], TimeValue::Beats(1.0), |_| {}),
        chaser(B, &[s(2), s(3)], TimeValue::Beats(1.0), |_| {}),
        chaser(BOX, &[A, B], TimeValue::Beats(1.0), |c| {
            c.advance = ChaserAdvance::Manual;
            c.fade = TimeValue::Ms(200);
            container(c);
        }),
    ] {
        ok(&mut e, 0, Command::SetFunction { function: f });
    }
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![Widget {
                    id: NEXT,
                    kind: WidgetKind::Button {
                        action: ButtonAction::Next,
                    },
                    props: WidgetProps::default(),
                    function: Some(BOX),
                    children: Vec::new(),
                }],
            },
        },
    );
    ok(&mut e, 0, Command::SetBpm { bpm: 120.0 });
    e
}

fn press(e: &mut Engine, now: u64) {
    ok(e, now, Command::WidgetPress { id: NEXT });
    ok(e, now, Command::WidgetRelease { id: NEXT });
}

fn active(e: &Engine) -> klight_model::ActiveFunction {
    e.snapshot()
        .state
        .active
        .iter()
        .find(|a| a.id == BOX)
        .cloned()
        .unwrap()
}

#[test]
fn the_inner_chaser_plays_on_its_own_holds_while_the_container_stays() {
    let mut e = rig(|_| {});
    ok(&mut e, 0, Command::StartFunction { id: BOX });
    e.tick(10 * MS);
    assert_eq!(active(&e).position, Some(0));
    assert_eq!(active(&e).playing, vec![A, FunctionId(1)]);
    // It fades in with the fade of the container's step (200 ms).
    assert!(dmx(&e, 1) < 255);
    e.tick(300 * MS);
    assert_eq!(dmx(&e, 1), 255);
    e.tick(600 * MS);
    assert_eq!(
        active(&e).playing,
        vec![A, FunctionId(2)],
        "A's second step"
    );
    assert_eq!((dmx(&e, 1), dmx(&e, 2)), (0, 255));
    e.tick(1_100 * MS);
    assert_eq!(active(&e).playing, vec![A, FunctionId(3)]);
    // It loops.
    e.tick(1_600 * MS);
    assert_eq!(active(&e).playing, vec![A, FunctionId(1)]);
    assert_eq!(active(&e).position, Some(0), "the container did not move");
}

#[test]
fn next_goes_to_the_next_chaser_fading_with_the_step_fade() {
    let mut e = rig(|_| {});
    ok(&mut e, 0, Command::StartFunction { id: BOX });
    e.tick(10 * MS);
    press(&mut e, 20 * MS);
    e.tick(21 * MS);
    assert_eq!(active(&e).position, Some(1));
    assert_eq!(active(&e).playing, vec![B, FunctionId(2)]);
    // Halfway through the 200 ms fade: B's scene half in, A's half out.
    e.tick(120 * MS);
    let (d1, d2) = (dmx(&e, 1), dmx(&e, 2));
    assert!(d1 > 0 && d1 < 255, "{d1}");
    assert!(d2 > 0 && d2 < 255, "{d2}");
    e.tick(400 * MS);
    assert_eq!((dmx(&e, 1), dmx(&e, 2)), (0, 255));
    // B has two steps and goes on by itself; the container stays on B.
    e.tick(900 * MS);
    assert_eq!(active(&e).playing, vec![B, FunctionId(3)]);
    assert_eq!(active(&e).position, Some(1));
    // Next again: the list loops back to A, from its first step.
    press(&mut e, 1_000 * MS);
    e.tick(1_010 * MS);
    assert_eq!(active(&e).position, Some(0));
    assert_eq!(active(&e).playing, vec![A, FunctionId(1)]);
}

#[test]
fn a_chaser_by_hand_inside_stays_on_its_first_step() {
    let mut e = rig(|_| {});
    let s = |n| FunctionId(n);
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: chaser(A, &[s(1), s(2)], TimeValue::Beats(1.0), |c| {
                c.advance = ChaserAdvance::Manual;
            }),
        },
    );
    ok(&mut e, 0, Command::StartFunction { id: BOX });
    e.tick(5_000 * MS);
    assert_eq!(active(&e).playing, vec![A, FunctionId(1)]);
}

#[test]
fn a_single_shot_inside_ends_dark_until_the_container_moves_on() {
    let mut e = rig(|_| {});
    let s = |n| FunctionId(n);
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: chaser(A, &[s(1), s(2)], TimeValue::Beats(1.0), |c| {
                c.run_mode = klight_model::function::RunMode::SingleShot;
            }),
        },
    );
    ok(&mut e, 0, Command::StartFunction { id: BOX });
    for t in 1..=40u64 {
        e.tick(t * 50 * MS);
    }
    assert_eq!(active(&e).playing, vec![A]);
    assert_eq!(dmx(&e, 1), 0);
    assert_eq!(dmx(&e, 2), 0);
    press(&mut e, 2_100 * MS);
    e.tick(2_110 * MS);
    assert_eq!(active(&e).playing, vec![B, FunctionId(2)]);
}

#[test]
fn a_shuffled_container_changed_on_the_bar_visits_every_chaser_and_loops() {
    let mut e = rig(|c| {
        c.shuffle = true;
        c.quantize = Some(4.0);
    });
    ok(&mut e, 0, Command::StartFunction { id: BOX });
    e.tick(10 * MS);
    let mut seen = vec![active(&e).position.unwrap()];
    for bar in 1..=10u64 {
        let at = bar * 2_000 * MS;
        press(&mut e, at - 900 * MS);
        e.tick(at - 10 * MS);
        assert_eq!(active(&e).position.unwrap(), *seen.last().unwrap());
        e.tick(at);
        seen.push(active(&e).position.unwrap());
        // The chaser that plays is the one of the step.
        assert_eq!(
            active(&e).playing[0],
            [A, B][*seen.last().unwrap() as usize]
        );
    }
    assert!(seen.windows(2).all(|w| w[0] != w[1]), "{seen:?}");
}

#[test]
fn a_chaser_cannot_include_itself_or_a_chaser_with_chasers() {
    let mut e = rig(|_| {});
    // Itself.
    let refused = err(
        &mut e,
        0,
        Command::SetFunction {
            function: chaser(A, &[A], TimeValue::Beats(1.0), |_| {}),
        },
    );
    assert!(
        matches!(refused, CommandError::InvalidValue { .. }),
        "{refused:?}"
    );
    // The container is a chaser with chaser steps: not a step.
    let other = FunctionId(40);
    let refused = err(
        &mut e,
        0,
        Command::SetFunction {
            function: chaser(other, &[BOX], TimeValue::Beats(1.0), |_| {}),
        },
    );
    assert!(
        matches!(refused, CommandError::InvalidValue { .. }),
        "{refused:?}"
    );
    // A, a step of the container, cannot get chaser steps.
    let refused = err(
        &mut e,
        0,
        Command::SetFunction {
            function: chaser(A, &[B], TimeValue::Beats(1.0), |_| {}),
        },
    );
    assert!(
        matches!(refused, CommandError::InvalidValue { .. }),
        "{refused:?}"
    );
    // The model's rule says the same.
    let show = e.show();
    assert!(show.chaser_step_error(A, A).is_some());
    assert!(show.chaser_step_error(other, BOX).is_some());
    assert!(show.chaser_step_error(A, B).is_some());
    assert!(
        show.chaser_step_error(other, B).is_none(),
        "B is fine as a step"
    );
    assert!(show.chaser_step_error(other, FunctionId(1)).is_none());
}

#[test]
fn two_levels_in_a_file_drop_the_inner_step_with_a_warning() {
    // Written by hand: the engine would have refused it.
    let mut show = test_show();
    for (id, t) in [(1, fixture(DIM1)), (2, fixture(DIM2))] {
        show.functions
            .push(scene(id, vec![explicit(t, intensity(1.0))], 0));
    }
    let s = |n| FunctionId(n);
    show.functions
        .push(chaser(A, &[s(1)], TimeValue::Beats(1.0), |_| {}));
    show.functions
        .push(chaser(B, &[A, s(2)], TimeValue::Beats(1.0), |_| {}));
    show.functions
        .push(chaser(BOX, &[B, A], TimeValue::Beats(1.0), |_| {}));
    let mut e = engine(show);
    e.tick(0);
    let warnings = e.snapshot().warnings;
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    ok(&mut e, 0, Command::StartFunction { id: BOX });
    e.tick(10 * MS);
    assert_eq!(active(&e).playing, vec![A, FunctionId(1)]);
}

#[test]
fn editing_the_inner_chaser_while_the_container_plays_goes_on() {
    let mut e = rig(|_| {});
    ok(&mut e, 0, Command::StartFunction { id: BOX });
    e.tick(600 * MS);
    assert_eq!(active(&e).playing, vec![A, FunctionId(2)]);
    let s = |n| FunctionId(n);
    // A gets a fourth step, then loses steps below the one it is on.
    ok(
        &mut e,
        700 * MS,
        Command::SetFunction {
            function: chaser(A, &[s(1), s(2), s(3), s(1)], TimeValue::Beats(1.0), |_| {}),
        },
    );
    e.tick(710 * MS);
    assert_eq!(active(&e).playing, vec![A, FunctionId(2)], "kept its step");
    ok(
        &mut e,
        800 * MS,
        Command::SetFunction {
            function: chaser(A, &[s(3)], TimeValue::Beats(1.0), |_| {}),
        },
    );
    e.tick(810 * MS);
    assert_eq!(active(&e).playing, vec![A, FunctionId(3)], "clamped");
}

#[test]
fn a_restored_container_plays_its_chaser_from_the_start() {
    let mut e = rig(|_| {});
    ok(&mut e, 0, Command::StartFunction { id: BOX });
    press(&mut e, 20 * MS);
    e.tick(700 * MS);
    let saved = e.snapshot().state;
    let mut b = engine(e.show().as_ref().clone());
    assert!(b.restore(0, &saved).is_empty());
    b.tick(10 * MS);
    assert_eq!(active(&b).position, Some(1));
    assert_eq!(active(&b).playing, vec![B, FunctionId(2)]);
}

#[test]
fn what_a_running_container_uses_is_frozen_for_the_sandbox() {
    let e = rig(|_| {});
    let f = klight_engine_core::sandbox::frozen(e.show(), &[BOX]);
    for id in [BOX, A, B, FunctionId(1), FunctionId(2), FunctionId(3)] {
        assert!(f.functions.contains(&id), "{id:?}");
    }
    assert!(f.fixtures.contains(&DIM1) && f.fixtures.contains(&RGB));
}
