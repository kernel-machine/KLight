//! A shuffled chaser plays every step once per pass, in a new random order
//! each pass (SPEC §7.5).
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

const CHASE: FunctionId = FunctionId(10);
const NEXT: WidgetId = WidgetId(1);
const PREV: WidgetId = WidgetId(2);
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

/// A chaser of `n` steps (the three scenes over and over), shuffled, with
/// Next and Previous buttons.
fn rig(n: usize, advance: ChaserAdvance, shuffle: bool) -> Engine {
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
    let steps = (0..n)
        .map(|i| ChaserStep {
            scene: FunctionId(1 + (i as u32 % 3)),
            hold: None,
            fade: None,
        })
        .collect();
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: Function {
                id: CHASE,
                folder: None,
                name: "chase".into(),
                kind: FunctionKind::Chaser(Chaser {
                    steps,
                    hold: TimeValue::Beats(1.0),
                    advance,
                    shuffle,
                    ..Default::default()
                }),
            },
        },
    );
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![
                    button(NEXT, ButtonAction::Next),
                    button(PREV, ButtonAction::Previous),
                ],
            },
        },
    );
    ok(&mut e, 0, Command::SetBpm { bpm: 120.0 });
    e
}

fn press(e: &mut Engine, id: WidgetId, now: u64) {
    ok(e, now, Command::WidgetPress { id });
    ok(e, now, Command::WidgetRelease { id });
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

/// Starts the chaser and presses Next `times` times: the step it was on at
/// the start, then after each press.
fn walk(e: &mut Engine, times: usize) -> Vec<u32> {
    ok(e, 0, Command::StartFunction { id: CHASE });
    e.tick(MS);
    let mut seen = vec![position(e)];
    for i in 0..times {
        let now = (10 + i as u64) * 1000 * MS;
        press(e, NEXT, now);
        e.tick(now + MS);
        seen.push(position(e));
    }
    seen
}

#[test]
fn every_pass_plays_all_the_steps_in_a_new_order_without_repeating_across_passes() {
    let mut e = rig(5, ChaserAdvance::Manual, true);
    let seen = walk(&mut e, 50 * 5 - 1);
    let passes: Vec<&[u32]> = seen.chunks(5).collect();
    assert_eq!(passes.len(), 50);
    for pass in &passes {
        let mut sorted = pass.to_vec();
        sorted.sort_unstable();
        assert_eq!(sorted, vec![0, 1, 2, 3, 4], "{pass:?}");
    }
    assert!(
        seen.windows(2).all(|w| w[0] != w[1]),
        "the same step twice in a row: {seen:?}"
    );
    assert!(
        passes.iter().any(|p| *p != passes[0]),
        "every pass in the same order"
    );
}

#[test]
fn a_shuffled_chaser_with_a_single_step_stays_on_it() {
    let mut e = rig(1, ChaserAdvance::Manual, true);
    assert_eq!(walk(&mut e, 4), vec![0; 5]);
}

#[test]
fn previous_goes_back_in_the_random_order() {
    let mut e = rig(5, ChaserAdvance::Manual, true);
    let seen = walk(&mut e, 3);
    for (i, back) in [seen[2], seen[1], seen[0]].into_iter().enumerate() {
        let now = (100 + i as u64) * 1000 * MS;
        press(&mut e, PREV, now);
        e.tick(now + MS);
        assert_eq!(position(&e), back);
    }
}

#[test]
fn a_timed_shuffled_chaser_loops_through_new_orders_by_itself() {
    let mut e = rig(4, ChaserAdvance::Timed, true);
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    e.tick(10 * MS);
    let mut seen = vec![position(&e)];
    // 500 ms a step.
    for i in 1..=60u64 {
        e.tick(i * 500 * MS + 10 * MS);
        seen.push(position(&e));
    }
    assert!(seen.windows(2).all(|w| w[0] != w[1]), "{seen:?}");
    for pass in seen.chunks(4).filter(|p| p.len() == 4) {
        let mut sorted = pass.to_vec();
        sorted.sort_unstable();
        assert_eq!(sorted, vec![0, 1, 2, 3], "{pass:?}");
    }
}

#[test]
fn a_restored_chaser_goes_on_in_the_same_order() {
    let mut a = rig(5, ChaserAdvance::Manual, true);
    walk(&mut a, 7);
    let saved = a.snapshot().state;
    assert!(saved.active.iter().any(|f| f.shuffle.is_some()));
    let mut b = engine(a.show().as_ref().clone());
    assert!(b.restore(0, &saved).is_empty());
    b.tick(0);
    assert_eq!(position(&b), position(&a));
    for i in 0..20u64 {
        let now = (500 + i) * 1000 * MS;
        press(&mut a, NEXT, now);
        a.tick(now + MS);
        press(&mut b, NEXT, now);
        b.tick(now + MS);
        assert_eq!(position(&a), position(&b), "after {} presses", i + 1);
    }
}

#[test]
fn an_unshuffled_chaser_has_no_random_order() {
    let mut e = rig(3, ChaserAdvance::Manual, false);
    assert_eq!(walk(&mut e, 4), vec![0, 1, 2, 0, 1]);
    assert!(e
        .snapshot()
        .state
        .active
        .iter()
        .all(|f| f.shuffle.is_none()));
}

#[test]
fn editing_a_shuffled_chaser_while_it_plays_keeps_it_going() {
    let mut e = rig(5, ChaserAdvance::Manual, true);
    walk(&mut e, 2);
    // Fewer steps: the order is made again; no panic, every press moves on.
    let f = Function {
        id: CHASE,
        folder: None,
        name: "chase".into(),
        kind: FunctionKind::Chaser(Chaser {
            steps: (0..3)
                .map(|i| ChaserStep {
                    scene: FunctionId(1 + i),
                    hold: None,
                    fade: None,
                })
                .collect(),
            hold: TimeValue::Beats(1.0),
            advance: ChaserAdvance::Manual,
            shuffle: true,
            ..Default::default()
        }),
    };
    ok(&mut e, 50_000 * MS, Command::SetFunction { function: f });
    let mut seen = vec![position(&e)];
    for i in 0..6u64 {
        let now = (60_000 + i * 1000) * MS;
        press(&mut e, NEXT, now);
        e.tick(now + MS);
        seen.push(position(&e));
    }
    assert!(seen.iter().all(|&p| p < 3), "{seen:?}");
    assert!(seen.windows(2).all(|w| w[0] != w[1]), "{seen:?}");
}
