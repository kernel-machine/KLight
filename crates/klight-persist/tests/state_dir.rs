//! With a state directory, what the software keeps about a show besides the
//! show file (backups, runtime state, sandbox log) goes there, one folder per
//! show, and nothing is left beside the show file the user chose.
//!
//! The state directory is set once per process, so this is one test in a
//! binary of its own.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::path::Path;

use klight_model::Show;
use klight_persist::*;

fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

#[test]
fn backups_runtime_and_sandbox_leave_the_show_folder_alone() {
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join("state");
    assert!(set_state_dir(state.clone()));
    assert!(!set_state_dir(root.path().join("other")), "set only once");

    let gigs = root.path().join("gigs");
    let show_path = gigs.join("MyShow.klight.json");
    save_show(&show_path, &Show::new("one"), 3).unwrap();
    save_show(&show_path, &Show::new("two"), 3).unwrap();
    save_runtime(&runtime_path(&show_path), &Default::default()).unwrap();
    save_sandbox_log(&sandbox_path(&show_path), &Default::default()).unwrap();

    // Beside the show: the show, nothing else.
    assert_eq!(names(&gigs), ["MyShow.klight.json"]);

    // In the state directory: one folder for the show, with everything of it.
    let folders = names(&state);
    assert_eq!(folders.len(), 1, "{folders:?}");
    let folder = state.join(&folders[0]);
    assert!(folders[0].starts_with("MyShow.klight.json-"), "{folders:?}");
    assert_eq!(names(&folder), ["backups", "runtime.json", "sandbox.json"]);
    assert_eq!(names(&folder.join("backups")), ["001.json"]);
    assert_eq!(list_backups(&show_path), [folder.join("backups/001.json")]);

    // The same path always finds the same folder (also spelled with `.`).
    let again = gigs.join(".").join("MyShow.klight.json");
    assert_eq!(runtime_path(&again), runtime_path(&show_path));

    // Another show with the same file name elsewhere does not share it.
    let other = root.path().join("other-gigs").join("MyShow.klight.json");
    assert_ne!(runtime_path(&other), runtime_path(&show_path));
    assert!(list_backups(&other).is_empty());

    // A damaged show still falls back to its backup.
    std::fs::write(&show_path, b"{ not json").unwrap();
    let loaded = load_show(&show_path).unwrap();
    assert_eq!(loaded.show.name, "one");
    assert_eq!(loaded.from_backup, Some(folder.join("backups/001.json")));
}
