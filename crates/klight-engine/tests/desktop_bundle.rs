//! The desktop shell (`src-tauri`, not part of the workspace) must bundle and
//! pass to the engine everything the engine loads from disk. These tests read
//! its sources, so they run in the workspace without building Tauri.
#![allow(clippy::unwrap_used)]

#[path = "../../../src-tauri/src/engine_args.rs"]
mod engine_args;
#[path = "../../../src-tauri/src/issue_url.rs"]
mod issue_url;
#[path = "../../../src-tauri/src/show_file.rs"]
mod show_file;

use std::ffi::OsString;
use std::path::Path;

fn value_of(args: &[OsString], flag: &str) -> Option<OsString> {
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1).cloned()
}

fn tauri_config() -> serde_json::Value {
    let text = include_str!("../../../src-tauri/tauri.conf.json");
    serde_json::from_str(text).unwrap()
}

#[test]
fn engine_gets_the_qlcplus_profiles_from_the_bundle() {
    let res = Path::new("/res");
    let args = engine_args::engine_args(
        res,
        Path::new("/d"),
        Path::new("/d/show.json"),
        Path::new("/d/logs"),
    );
    assert_eq!(
        value_of(&args, "--qlcplus-profiles"),
        Some(res.join("qlcplus-profiles").into())
    );
    assert_eq!(
        value_of(&args, "--profiles"),
        Some(res.join("profiles").into())
    );
}

#[test]
fn the_backups_and_runtime_state_go_to_the_app_data_not_beside_the_show() {
    let args = engine_args::engine_args(
        Path::new("/res"),
        Path::new("/d"),
        Path::new("/gigs/show.json"),
        Path::new("/d/logs"),
    );
    assert_eq!(
        value_of(&args, "--state-dir"),
        Some(Path::new("/d").join("state").into())
    );
}

#[test]
fn the_bundle_contains_the_qlcplus_profiles() {
    let cfg = tauri_config();
    let resources = cfg["bundle"]["resources"].as_object().unwrap();
    assert_eq!(
        resources
            .get("../profiles/qlcplus/")
            .and_then(|v| v.as_str()),
        Some(format!("{}/", engine_args::QLCPLUS_PROFILES_DIR).as_str())
    );
}

#[test]
fn the_installer_associates_the_show_extension_with_the_app() {
    let config = tauri_config();
    let associations = config["bundle"]["fileAssociations"].as_array().unwrap();
    assert!(
        associations
            .iter()
            .any(|a| a["ext"] == serde_json::json!([show_file::SHOW_EXTENSION])),
        "no file association for .{}",
        show_file::SHOW_EXTENSION
    );
}

#[test]
fn the_page_may_ask_for_the_show_it_was_launched_with() {
    let capability = include_str!("../../../src-tauri/capabilities/default.json");
    assert!(capability.contains("allow-take-pending-show"));
    let build = include_str!("../../../src-tauri/build.rs");
    assert!(build.contains("\"take_pending_show\""));
}

#[test]
fn a_launch_opens_the_klight_file_it_is_given() {
    let args = |a: &[&str]| a.iter().map(OsString::from).collect::<Vec<_>>();
    assert_eq!(
        show_file::show_in_args(args(&["--flag", "/s/gig.klight"])),
        Some("/s/gig.klight".into())
    );
    assert_eq!(
        show_file::show_in_args(args(&["C:\\Shows\\GIG.KLIGHT"])),
        Some("C:\\Shows\\GIG.KLIGHT".into())
    );
    assert_eq!(show_file::show_in_args(args(&[])), None);
    assert_eq!(
        show_file::show_in_args(args(&["/s/data.json", "x.klight.json"])),
        None
    );
}

#[test]
fn the_default_show_is_klight_unless_the_old_one_is_what_the_user_has() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    assert_eq!(show_file::default_show(data), data.join("show.klight"));
    std::fs::write(data.join("show.klight.json"), "{}").unwrap();
    assert_eq!(show_file::default_show(data), data.join("show.klight.json"));
    std::fs::write(data.join("show.klight"), "{}").unwrap();
    assert_eq!(show_file::default_show(data), data.join("show.klight"));
}

#[test]
fn a_relative_show_path_is_taken_from_where_the_launch_was_made() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path();
    assert_eq!(
        show_file::absolute("gig.klight".into(), cwd),
        cwd.join("gig.klight")
    );
    let elsewhere = cwd.join("other").join("gig.klight");
    assert_eq!(
        show_file::absolute(elsewhere.clone(), Path::new("/x")),
        elsewhere
    );
}

#[test]
fn the_engine_version_is_the_one_the_release_uses() {
    let cfg = tauri_config();
    assert_eq!(Some(klight_api::VERSION), cfg["version"].as_str());
}

#[test]
fn the_supervisor_gets_the_crash_folder_in_the_app_data() {
    let args = engine_args::supervisor_args(Path::new("/d"));
    assert_eq!(
        value_of(&args, "--crash-dir"),
        Some(Path::new("/d").join("crashes").into())
    );
    // Before the `--` of the engine's arguments, which the supervisor reads.
    assert!(!args.iter().any(|a| a == "--"));
}

#[test]
fn only_the_project_issue_page_can_be_opened_in_the_browser() {
    assert!(issue_url::allowed(
        "https://github.com/kernel-machine/KLight/issues/new?labels=crash&title=a%20b&body=c"
    ));
    for refused in [
        "https://github.com/kernel-machine/KLight/issues",
        "https://github.com/kernel-machine/KLight/issues/new",
        "https://github.com/other/KLight/issues/new?x=1",
        "http://github.com/kernel-machine/KLight/issues/new?x=1",
        "https://github.com.evil.example/kernel-machine/KLight/issues/new?x=1",
        "file:///etc/passwd",
        "https://github.com/kernel-machine/KLight/issues/new?x=1 y",
        "https://github.com/kernel-machine/KLight/issues/new?x=1\n",
        "",
    ] {
        assert!(!issue_url::allowed(refused), "{refused}");
    }
}

/// WebKitGTK with the NVIDIA driver: a web process that has replaced a
/// WebGL context (the 3D view) segfaults while it tears down, and Ubuntu
/// shows a crash report after the window closes. The shell kills the web
/// process before a window closes, so it never runs that teardown.
#[test]
fn closing_a_window_kills_its_web_process_first() {
    let main = include_str!("../../../src-tauri/src/main.rs");
    assert!(main.contains("WindowEvent::CloseRequested"));
    assert!(main.contains("web_process::terminate("));
    let module = include_str!("../../../src-tauri/src/web_process.rs");
    assert!(module.contains("terminate_web_process()"));
}

#[test]
fn the_shell_declares_and_allows_the_issue_command() {
    let build = include_str!("../../../src-tauri/build.rs");
    assert!(build.contains("\"open_issue_url\""));
    let caps = include_str!("../../../src-tauri/capabilities/default.json");
    assert!(caps.contains("allow-open-issue-url"));
    let main = include_str!("../../../src-tauri/src/main.rs");
    assert!(main.contains("supervisor_args(&data)"));
}
