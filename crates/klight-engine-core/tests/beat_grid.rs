//! Chasers and effects timed in beats count on the beat grid, so that their
//! steps and cycles fall on the beats of the clock, and on the taps (SPEC §8.4).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::function::{Direction, MovementShape, RunMode};
use klight_model::*;

const MS: u64 = 1_000;

/// A looping chaser (id 10) of two steps of `hold` each: dimmer 1, then
/// dimmer 2. 120 BPM.
fn chaser_engine(hold: TimeValue) -> Engine {
    let mut e = engine(test_show());
    for (id, dimmer) in [(1, DIM1), (2, DIM2)] {
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: scene(id, vec![explicit(fixture(dimmer), intensity(1.0))], 0),
            },
        );
    }
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: Function {
                id: FunctionId(10),
                folder: None,
                name: "chase".into(),
                kind: FunctionKind::Chaser(Chaser {
                    steps: [1, 2]
                        .map(|scene| ChaserStep {
                            scene: FunctionId(scene),
                            hold: None,
                            fade: None,
                        })
                        .to_vec(),
                    hold,
                    fade: TimeValue::ZERO,
                    direction: Direction::Forward,
                    run_mode: RunMode::Loop,
                    ..Default::default()
                }),
            },
        },
    );
    ok(&mut e, 0, Command::SetBpm { bpm: 120.0 });
    e
}

/// The times, in `from..=to` (10 ms ticks), at which the chaser changed step.
fn changes(e: &mut Engine, from: u64, to: u64, taps: &[u64]) -> Vec<u64> {
    let mut out = Vec::new();
    let mut last = None;
    for t in (from..=to).step_by(10_000) {
        if taps.contains(&t) {
            ok(e, t, Command::TapTempo);
        }
        e.tick(t);
        let step = (dmx(e, 1), dmx(e, 2));
        if last.is_some_and(|l| l != step) {
            out.push(t);
        }
        last = Some(step);
    }
    out
}

#[test]
fn a_chaser_started_late_in_a_beat_changes_step_on_the_next_beats() {
    let mut e = chaser_engine(TimeValue::Beats(1.0));
    // 0.6 beats in: it counts from beat 1, so its first step is longer.
    e.tick(300 * MS);
    ok(
        &mut e,
        300 * MS,
        Command::StartFunction { id: FunctionId(10) },
    );
    assert_eq!(
        changes(&mut e, 300 * MS, 2_000 * MS, &[]),
        vec![1_000 * MS, 1_500 * MS, 2_000 * MS]
    );
}

#[test]
fn a_chaser_started_early_in_a_beat_counts_from_that_beat() {
    let mut e = chaser_engine(TimeValue::Beats(1.0));
    // 0.4 beats in: it counts from beat 0, so its first step is shorter.
    e.tick(200 * MS);
    ok(
        &mut e,
        200 * MS,
        Command::StartFunction { id: FunctionId(10) },
    );
    assert_eq!(
        changes(&mut e, 200 * MS, 1_500 * MS, &[]),
        vec![500 * MS, 1_000 * MS, 1_500 * MS]
    );
}

#[test]
fn steps_shorter_than_a_beat_count_from_their_own_grid() {
    let mut e = chaser_engine(TimeValue::Beats(0.25));
    ok(&mut e, 0, Command::SetBpm { bpm: 60.0 });
    // 0.3 beats in: the nearest quarter of a beat is 0.25, at 250 ms.
    e.tick(300 * MS);
    ok(
        &mut e,
        300 * MS,
        Command::StartFunction { id: FunctionId(10) },
    );
    assert_eq!(
        changes(&mut e, 300 * MS, 1_000 * MS, &[]),
        vec![500 * MS, 750 * MS, 1_000 * MS]
    );
}

#[test]
fn the_steps_of_a_running_chaser_follow_the_taps() {
    let mut e = chaser_engine(TimeValue::Beats(1.0));
    e.tick(300 * MS);
    ok(
        &mut e,
        300 * MS,
        Command::StartFunction { id: FunctionId(10) },
    );
    // Two taps 600 ms apart (100 BPM): the second is a beat, and the steps
    // change on it and every 600 ms after, as they would on more taps.
    let got = changes(&mut e, 300 * MS, 3_500 * MS, &[1_350 * MS, 1_950 * MS]);
    assert_eq!(
        got,
        vec![1_000 * MS, 1_500 * MS, 1_950 * MS, 2_550 * MS, 3_150 * MS],
        "{got:?}"
    );
}

#[test]
fn going_to_a_step_by_hand_keeps_the_chaser_on_the_beat() {
    let mut e = chaser_engine(TimeValue::Beats(1.0));
    ok(&mut e, 0, Command::StartFunction { id: FunctionId(10) });
    e.tick(0);
    // 0.7 beats into the first step, the operator goes to the next one.
    e.tick(350 * MS);
    ok(
        &mut e,
        350 * MS,
        Command::ChaserGoTo {
            id: FunctionId(10),
            index: 1,
        },
    );
    assert_eq!(
        changes(&mut e, 350 * MS, 1_500 * MS, &[]),
        vec![1_000 * MS, 1_500 * MS]
    );
}

#[test]
fn a_step_in_milliseconds_gone_to_lasts_its_full_hold_from_then() {
    let mut e = chaser_engine(TimeValue::Ms(500));
    ok(&mut e, 0, Command::StartFunction { id: FunctionId(10) });
    e.tick(0);
    e.tick(300 * MS);
    ok(
        &mut e,
        300 * MS,
        Command::ChaserGoTo {
            id: FunctionId(10),
            index: 1,
        },
    );
    assert_eq!(
        changes(&mut e, 300 * MS, 1_300 * MS, &[]),
        vec![800 * MS, 1_300 * MS]
    );
}

fn circle(period: TimeValue) -> Function {
    Function {
        id: FunctionId(30),
        folder: None,
        name: "circle".into(),
        kind: FunctionKind::MovementEffect(MovementEffect {
            group: G_SPOTS,
            shape: MovementShape::Circle,
            center_pan: 0.0,
            center_tilt: 0.0,
            width: 90.0,
            height: 90.0,
            period,
            phase_spread: 0.0,
            direction: Direction::Forward,
            rotation: 0.0,
            mirror: MovementMirror::None,
            run_mode: RunMode::Loop,
            relative: false,
            area: None,
            fade_in: TimeValue::ZERO,
            fade_out: TimeValue::ZERO,
        }),
    }
}

fn pan_tilt(e: &Engine) -> Vec<u8> {
    [40, 41, 42, 43, 60, 61, 62, 63].map(|a| dmx(e, a)).to_vec()
}

#[test]
fn an_effect_in_beats_starts_its_cycle_on_the_nearest_beat() {
    // One started 0.6 beats in plays like one started on beat 1.
    let started = |at: u64| {
        let mut e = engine(test_show());
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: circle(TimeValue::Beats(4.0)),
            },
        );
        ok(&mut e, 0, Command::SetBpm { bpm: 120.0 });
        e.tick(at);
        ok(&mut e, at, Command::StartFunction { id: FunctionId(30) });
        e
    };
    let mut late = started(300 * MS);
    let mut on_beat = started(500 * MS);
    for t in [700 * MS, 1_100 * MS, 1_900 * MS] {
        late.tick(t);
        on_beat.tick(t);
        assert_eq!(pan_tilt(&late), pan_tilt(&on_beat), "at {t} µs");
    }
}

#[test]
fn a_matrix_effect_in_beats_starts_its_cycle_on_the_nearest_beat() {
    let started = |at: u64| {
        let mut e = engine(test_show());
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: Function {
                    id: FunctionId(40),
                    folder: None,
                    name: "chase".into(),
                    kind: FunctionKind::MatrixEffect(MatrixEffect {
                        group: G_PIXELS,
                        algorithm: MatrixAlgorithm::Chase {
                            color: Color::RED,
                            background: Color::BLACK,
                            width: 1,
                            tail: 0,
                        },
                        step: TimeValue::Beats(2.0),
                        direction: Direction::Forward,
                        axis: MatrixAxis::Horizontal,
                        controls: MatrixControls::Color,
                        run_mode: RunMode::Loop,
                        fade_in: TimeValue::ZERO,
                        fade_out: TimeValue::ZERO,
                    }),
                },
            },
        );
        ok(&mut e, 0, Command::SetBpm { bpm: 120.0 });
        e.tick(at);
        ok(&mut e, at, Command::StartFunction { id: FunctionId(40) });
        e
    };
    let reds = |e: &Engine| (0..4).map(|h| dmx(e, 100 + h * 3)).collect::<Vec<_>>();
    // One started 0.6 beats in plays like one started on beat 1.
    let mut late = started(300 * MS);
    let mut on_beat = started(500 * MS);
    for t in [600 * MS, 800 * MS, 1_100 * MS, 1_400 * MS] {
        late.tick(t);
        on_beat.tick(t);
        assert_eq!(reds(&late), reds(&on_beat), "at {t} µs");
    }
}
