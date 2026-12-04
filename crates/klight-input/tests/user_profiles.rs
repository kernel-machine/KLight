#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Saving and deleting user profiles.

use std::path::PathBuf;

use klight_input::user::{
    delete_user_profile, save_user_profile, valid_profile_id, UserProfileError,
};
use klight_input::{load_profiles, ProfileKind};
use serde_json::json;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("klight-user-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn palette() -> serde_json::Value {
    json!({
        "name": "My pad",
        "source": "created with the KLight profile wizard",
        "tested_on_hardware": true,
        "kind": "palette",
        "colors": [{"value": 0, "color": "#000000"}, {"value": 21, "color": "#00ff00"}],
        "simple_leds": [{"note": true, "index": 82, "on": 1}],
        "inactive_brightness": 0.25
    })
}

#[test]
fn ids_are_never_paths() {
    for ok in ["a", "my-pad-2", &"x".repeat(64)] {
        assert!(valid_profile_id(ok), "{ok}");
    }
    for bad in [
        "",
        "A",
        "../x",
        "a/b",
        "a.b",
        "a b",
        "é",
        &"x".repeat(65),
        "..",
        "a\\b",
    ] {
        assert!(!valid_profile_id(bad), "{bad}");
    }
}

#[test]
fn a_saved_profile_loads_back() {
    let dir = temp_dir("save");
    let saved = save_user_profile(&dir, "my-pad", palette()).unwrap();
    assert!(matches!(saved.kind, ProfileKind::Palette { .. }));
    let loaded = load_profiles(&dir);
    assert_eq!(loaded["my-pad"], saved);
    assert_eq!(loaded["my-pad"].inactive_brightness, 0.25);
    // No temporary file is left behind, and saving again replaces the file.
    save_user_profile(&dir, "my-pad", palette()).unwrap();
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_invalid_profile_writes_nothing() {
    let dir = temp_dir("invalid");
    let mut bad = palette();
    bad["colors"] = json!([]);
    let e = save_user_profile(&dir, "bad", bad).unwrap_err();
    assert!(e.to_string().contains("palette needs colors"), "{e}");
    let mut dim = palette();
    dim["inactive_brightness"] = json!(3.0);
    assert!(save_user_profile(&dir, "bad", dim).is_err());
    assert!(save_user_profile(&dir, "bad", json!({"kind": "palette"})).is_err());
    assert!(!dir.join("bad.toml").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_path_as_id_is_refused_before_anything_is_written() {
    let dir = temp_dir("traversal");
    let outside = dir.parent().unwrap().join("klight-escape.toml");
    for id in ["../klight-escape", "a/b", ""] {
        assert!(matches!(
            save_user_profile(&dir, id, palette()),
            Err(UserProfileError::BadId)
        ));
        assert!(matches!(
            delete_user_profile(&dir, id),
            Err(UserProfileError::BadId)
        ));
    }
    assert!(!outside.exists());
    assert!(!dir.exists());
}

#[test]
fn deleting_removes_the_file_once() {
    let dir = temp_dir("delete");
    save_user_profile(&dir, "gone", palette()).unwrap();
    assert!(delete_user_profile(&dir, "gone").unwrap());
    assert!(!delete_user_profile(&dir, "gone").unwrap());
    assert!(load_profiles(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
