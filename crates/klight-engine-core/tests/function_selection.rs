//! Several functions picked together in the FX tree are deleted or moved to a
//! folder by one command: one undo step, and nothing changes if any of them
//! cannot go.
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

const LOOKS: FolderId = FolderId(1);
const CHASES: FolderId = FolderId(2);
const CHASE: FunctionId = FunctionId(20);

fn ids(list: &[u32]) -> Vec<FunctionId> {
    list.iter().copied().map(FunctionId).collect()
}

/// Scenes 10, 11 and 12, a chaser, a folder for scenes and one for chasers.
fn rig() -> Engine {
    let mut e = engine(test_show());
    for id in [10, 11, 12] {
        let function = scene(id, vec![explicit(fixture(DIM1), intensity(1.0))], 0);
        ok(&mut e, 0, Command::SetFunction { function });
    }
    let chaser = Function {
        id: CHASE,
        folder: None,
        name: "chase".into(),
        kind: FunctionKind::Chaser(Chaser {
            steps: vec![ChaserStep {
                scene: FunctionId(10),
                hold: None,
                fade: None,
            }],
            hold: TimeValue::Ms(500),
            fade: TimeValue::ZERO,
            direction: Default::default(),
            run_mode: Default::default(),
            ..Default::default()
        }),
    };
    ok(&mut e, 0, Command::SetFunction { function: chaser });
    for (id, category, name) in [
        (LOOKS, FunctionCategory::Scene, "Looks"),
        (CHASES, FunctionCategory::Chaser, "Chases"),
    ] {
        let folder = FunctionFolder {
            id,
            category,
            name: name.into(),
            parent: None,
        };
        ok(&mut e, 0, Command::SetFunctionFolder { folder });
    }
    e
}

fn folder_of(e: &Engine, id: u32) -> Option<FolderId> {
    e.show().function(FunctionId(id)).unwrap().folder
}

#[test]
fn several_functions_are_deleted_in_one_undo_step() {
    let mut e = rig();
    ok(
        &mut e,
        0,
        Command::RemoveFunctions {
            ids: ids(&[10, 12, 20]),
        },
    );
    let left: Vec<FunctionId> = e.show().functions.iter().map(|f| f.id).collect();
    assert_eq!(left, ids(&[11]));
    ok(&mut e, 0, Command::Undo);
    assert_eq!(e.show().functions.len(), 4, "one undo brings all back");
}

#[test]
fn deleting_stops_nothing_if_one_function_is_unknown() {
    let mut e = rig();
    let r = err(
        &mut e,
        0,
        Command::RemoveFunctions {
            ids: ids(&[10, 99]),
        },
    );
    assert!(matches!(r, CommandError::NotFound { .. }), "{r:?}");
    assert!(e.show().function(FunctionId(10)).is_some());
    let r = err(&mut e, 0, Command::RemoveFunctions { ids: Vec::new() });
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
}

#[test]
fn several_functions_move_to_a_folder_of_their_type_in_one_undo_step() {
    let mut e = rig();
    ok(
        &mut e,
        0,
        Command::MoveFunctions {
            ids: ids(&[10, 11]),
            folder: Some(LOOKS),
        },
    );
    assert_eq!(
        (folder_of(&e, 10), folder_of(&e, 11), folder_of(&e, 12)),
        (Some(LOOKS), Some(LOOKS), None)
    );
    // Out of the folders, to the top level of their type: any type goes.
    ok(
        &mut e,
        0,
        Command::MoveFunctions {
            ids: ids(&[10, 20]),
            folder: None,
        },
    );
    assert_eq!((folder_of(&e, 10), folder_of(&e, 11)), (None, Some(LOOKS)));
    ok(&mut e, 0, Command::Undo);
    ok(&mut e, 0, Command::Undo);
    assert_eq!((folder_of(&e, 10), folder_of(&e, 11)), (None, None));
}

#[test]
fn a_folder_takes_only_functions_of_its_type() {
    let mut e = rig();
    for (list, folder) in [
        (ids(&[10, 20]), Some(LOOKS)),
        (ids(&[10]), Some(CHASES)),
        (ids(&[10]), Some(FolderId(42))),
        (ids(&[10, 99]), Some(LOOKS)),
        (Vec::new(), Some(LOOKS)),
    ] {
        let r = err(
            &mut e,
            0,
            Command::MoveFunctions {
                ids: list.clone(),
                folder,
            },
        );
        assert!(
            matches!(
                r,
                CommandError::InvalidValue { .. } | CommandError::NotFound { .. }
            ),
            "{list:?} → {folder:?}: {r:?}"
        );
    }
    // Nothing moved.
    assert!(e.show().functions.iter().all(|f| f.folder.is_none()));
}

#[test]
fn deleting_and_moving_several_functions_are_edits() {
    let remove = Command::RemoveFunctions { ids: ids(&[10]) };
    let r#move = Command::MoveFunctions {
        ids: ids(&[10]),
        folder: None,
    };
    for c in [remove, r#move] {
        assert!(c.is_edit() && !c.is_playback(), "{c:?}");
    }
}
