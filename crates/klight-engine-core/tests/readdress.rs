//! The patch grid moves fixtures to other addresses by dragging: a drop
//! moves one or swaps two, in one undo step, and is refused with the reason
//! when a fixture would leave its universe or overlap another.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::readdress::{plan, AddressMove};
use klight_model::*;

fn address(e: &Engine, id: FixtureId) -> u16 {
    e.show().fixture(id).unwrap().address
}

fn drop(e: &mut Engine, id: FixtureId, at: i32) -> Result<CommandOutcome, CommandError> {
    let moves = plan(e.show(), id, at).map_err(|e| CommandError::invalid(e.to_string()))?;
    e.apply(0, ui(0, Command::ReaddressFixtures { moves }))
        .result
}

#[test]
fn a_drop_moves_or_swaps_in_one_undo_step() {
    let mut e = engine(test_show());
    // RGB (3 channels at 10) onto free channels.
    drop(&mut e, RGB, 200).unwrap();
    assert_eq!(address(&e, RGB), 200);
    // Dim 1 onto Dim 2: they exchange addresses.
    drop(&mut e, DIM1, 2).unwrap();
    assert_eq!((address(&e, DIM1), address(&e, DIM2)), (2, 1));
    ok(&mut e, 0, Command::Undo);
    assert_eq!((address(&e, DIM1), address(&e, DIM2)), (1, 2));
    ok(&mut e, 0, Command::Undo);
    assert_eq!(address(&e, RGB), 10);
}

#[test]
fn the_engine_refuses_moves_that_overlap_or_leave_the_universe() {
    let mut e = engine(test_show());
    let mv = |fixture, address| AddressMove { fixture, address };
    let r = err(
        &mut e,
        0,
        Command::ReaddressFixtures {
            moves: vec![mv(RGB, 1)],
        },
    );
    assert_eq!(
        r.to_string(),
        CommandError::invalid("RGB at 1 would overlap Dim 1, Dim 2").to_string()
    );
    let r = err(
        &mut e,
        0,
        Command::ReaddressFixtures {
            moves: vec![mv(RGBW, 510)],
        },
    );
    assert!(r.to_string().contains("512"), "{r}");
    assert_eq!(address(&e, RGB), 10);
    assert_eq!(address(&e, RGBW), 20);
}
