//! The desktop shell's startup log (`src-tauri/src/startup_log.rs`, not part
//! of the workspace): its timestamps must line up with the engine's log, and
//! what the page writes stays one line. Read from the shell's sources, so it
//! runs without building Tauri.
#![allow(clippy::unwrap_used)]

#[path = "../../../src-tauri/src/startup_log.rs"]
mod startup_log;

use std::time::{Duration, UNIX_EPOCH};

use startup_log::{
    clean_stage, keep_supervisor_line, utc_timestamp, StartupLog, MAX_BYTES, MAX_STAGE_CHARS,
};

#[test]
fn timestamps_use_the_engine_log_format_in_utc() {
    assert_eq!(utc_timestamp(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
    // 2026-12-06T09:37:17.674Z, the start of a slow launch's engine log.
    let at = UNIX_EPOCH + Duration::from_millis(1_796_549_837_674);
    assert_eq!(utc_timestamp(at), "2026-12-06T09:37:17.674Z");
    // A leap day.
    let leap = UNIX_EPOCH + Duration::from_secs(1_709_164_800);
    assert_eq!(utc_timestamp(leap), "2024-02-29T00:00:00.000Z");
}

#[test]
fn a_stage_from_the_page_stays_one_short_line() {
    assert_eq!(clean_stage("  core ready\n"), "core ready");
    assert_eq!(clean_stage("a\nb\rc"), "a b c");
    let long = "x".repeat(500);
    assert_eq!(clean_stage(&long).chars().count(), MAX_STAGE_CHARS);
}

#[test]
fn lines_are_appended_and_a_big_log_starts_over() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("klight-desktop.log");

    let log = StartupLog::new();
    log.open(&path);
    log.line("first start");
    let log = StartupLog::new();
    log.open(&path);
    log.line("second start");
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].ends_with(" first start"));
    assert!(lines[1].ends_with(" second start"));
    assert!(
        lines[1].contains("Z +"),
        "wall time, then ms since launch: {}",
        lines[1]
    );

    std::fs::write(&path, vec![b'x'; usize::try_from(MAX_BYTES).unwrap() + 1]).unwrap();
    let log = StartupLog::new();
    log.open(&path);
    log.line("after a big log");
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.lines().count(), 1);
}

#[test]
fn a_log_that_cannot_open_does_not_stop_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let log = StartupLog::new();
    log.open(&dir.path().join("missing-dir").join("klight-desktop.log"));
    log.line("nowhere to go");
}

#[test]
fn the_supervisor_messages_and_panics_are_kept_the_engine_log_lines_not() {
    assert!(keep_supervisor_line(
        "[klight-supervisor] no heartbeat for 3001 ms: engine killed; restarting with state restore"
    ));
    assert!(keep_supervisor_line(
        "thread 'main' panicked at crates/klight-engine/src/main.rs:1:1:"
    ));
    assert!(!keep_supervisor_line(
        "2026-12-06T10:07:03.442650Z  INFO klight_api::server: API listening on 0.0.0.0:9400"
    ));
}
