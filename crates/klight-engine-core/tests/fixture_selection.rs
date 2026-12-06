//! Several fixtures ticked together in the Fixtures tree are unpatched in one
//! undo step, and nothing changes if one of them cannot go.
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

fn patched(e: &Engine) -> Vec<FixtureId> {
    e.show().fixtures.iter().map(|f| f.id).collect()
}

#[test]
fn several_fixtures_are_unpatched_in_one_undo_step() {
    let mut e = engine(test_show());
    let before = patched(&e);
    ok(
        &mut e,
        0,
        Command::UnpatchFixtures {
            ids: vec![DIM1, SPOT1, RGB],
        },
    );
    assert_eq!(patched(&e), vec![DIM2, RGBW, SPOT2, BAR]);
    // Their group members go with them, as for a single unpatch.
    let members = |g| {
        e.show()
            .groups
            .iter()
            .find(|x| x.id == g)
            .unwrap()
            .members
            .iter()
            .map(|m| m.fixture)
            .collect::<Vec<_>>()
    };
    assert_eq!(members(G_DIMMERS), vec![DIM2]);
    assert_eq!(members(G_SPOTS), vec![SPOT2]);
    ok(&mut e, 0, Command::Undo);
    assert_eq!(patched(&e), before, "one undo brings all back");
}

#[test]
fn unpatching_changes_nothing_if_one_fixture_is_unknown() {
    let mut e = engine(test_show());
    let r = err(
        &mut e,
        0,
        Command::UnpatchFixtures {
            ids: vec![DIM1, FixtureId(99)],
        },
    );
    assert!(matches!(r, CommandError::NotFound { .. }), "{r:?}");
    assert!(e.show().fixture(DIM1).is_some());
    let r = err(&mut e, 0, Command::UnpatchFixtures { ids: Vec::new() });
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
}
