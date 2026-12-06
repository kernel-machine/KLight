//! A save that fails (the show's folder became read-only, a share went
//! read-only) must not eat the backups: autosave retries it many times a
//! second, and before the fix each attempt rotated them, so within half a
//! second every backup was a copy of the same file and the older versions of
//! the show were gone.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::os::unix::fs::PermissionsExt;

use klight_model::Show;
use klight_persist::*;

#[test]
fn failed_saves_keep_the_older_versions_in_the_backups() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("gigs");
    let path = dir.join("show.json");
    for name in ["one", "two", "three"] {
        save_show(&path, &Show::new(name), 10).unwrap();
    }
    let names = |path: &std::path::Path| -> Vec<String> {
        list_backups(path)
            .iter()
            .map(|b| load_show(b).unwrap().show.name)
            .collect()
    };
    assert_eq!(names(&path), ["two", "one"]);

    // The folder of the show cannot be written any more; its backups can.
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let failed = (0..20)
        .map(|_| save_show(&path, &Show::new("four"), 10))
        .filter(Result::is_err)
        .count();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(failed, 20, "the saves were expected to fail");

    let kept = names(&path);
    assert!(
        kept.contains(&"two".to_owned()) && kept.contains(&"one".to_owned()),
        "the older versions were lost: {kept:?}"
    );
}
