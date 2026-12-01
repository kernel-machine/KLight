//! Commands that switch: the engine decides from its own state, so that two in
//! a row never see the same one.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_model::*;

#[test]
fn the_blackout_switches_at_every_command_even_within_a_tick() {
    let mut e = engine(test_show());
    let blackout = |e: &mut klight_engine_core::Engine, now| {
        e.tick(now);
        e.shared().snapshot.load().state.blackout
    };
    ok(&mut e, 0, Command::ToggleBlackout);
    assert!(blackout(&mut e, 1));
    ok(&mut e, 2, Command::ToggleBlackout);
    ok(&mut e, 2, Command::ToggleBlackout);
    assert!(blackout(&mut e, 3));
    ok(&mut e, 4, Command::ToggleBlackout);
    assert!(!blackout(&mut e, 5));
}

#[test]
fn a_function_starts_and_stops_in_turn() {
    let mut e = engine(test_show());
    let id = FunctionId(1);
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: scene(1, Vec::new(), 0),
        },
    );
    let running = |e: &mut klight_engine_core::Engine, now| {
        e.tick(now);
        !e.shared().snapshot.load().state.active.is_empty()
    };
    for n in 1..=4_u64 {
        ok(&mut e, n * 10, Command::ToggleFunction { id });
        assert_eq!(running(&mut e, n * 10 + 1), n % 2 == 1, "toggle {n}");
    }
    err(&mut e, 100, Command::ToggleFunction { id: FunctionId(99) });
}
