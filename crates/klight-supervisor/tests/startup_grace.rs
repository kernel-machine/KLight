//! An engine that is slow to start (the fixture library read from a cold disk
//! after the computer boots) must be given the startup grace, not the
//! heartbeat timeout: before the fix the supervisor killed it after the
//! heartbeat timeout and restarted it, again and again, until the disk cache
//! made a start fast enough (~20 s on the first launch after boot).
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A stand-in engine: the first run fails at once (so the slow start is a
/// restart, as on Windows the first spawn is late enough to count too), then
/// it is silent for `silent_s` seconds and beats every 100 ms.
fn fake_engine(dir: &std::path::Path, silent_s: f64) -> std::path::PathBuf {
    let path = dir.join("slow-engine.sh");
    let marker = dir.join("ran-once");
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\nif [ ! -f '{m}' ]; then touch '{m}'; exit 1; fi\nsleep {silent_s}\nwhile true; do echo HEARTBEAT 1; sleep 0.1; done\n",
            m = marker.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Runs the supervisor on `engine` for `run_for`; returns its stderr lines.
fn supervise(engine: &std::path::Path, extra: &[&str], run_for: Duration) -> Vec<String> {
    let mut sup = Command::new(env!("CARGO_BIN_EXE_klight-supervisor"))
        .args(["--engine", engine.to_str().unwrap()])
        .args(extra)
        .arg("--")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (tx, rx) = mpsc::channel::<String>();
    let stderr = sup.stderr.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });
    let start = Instant::now();
    let mut lines = Vec::new();
    while start.elapsed() < run_for {
        if let Ok(l) = rx.recv_timeout(Duration::from_millis(50)) {
            lines.push(l);
        }
    }
    sup.kill().unwrap();
    let _ = sup.wait();
    // The fake engine has no stdin to watch: stop it too.
    let _ = Command::new("pkill")
        .args(["-f", engine.to_str().unwrap()])
        .status();
    lines
}

#[test]
fn a_slow_start_gets_the_startup_grace_not_the_heartbeat_timeout() {
    let dir = tempfile::tempdir().unwrap();
    // Longer than the heartbeat timeout, shorter than the grace.
    let engine = fake_engine(dir.path(), 3.0);
    let lines = supervise(
        &engine,
        &["--timeout-ms", "1500", "--startup-grace-ms", "10000"],
        Duration::from_secs(5),
    );
    // The failing first run, then the slow one, which is left to start.
    let starts = lines.iter().filter(|l| l.contains("ENGINE_PID=")).count();
    assert_eq!(starts, 2, "the slow start was restarted: {lines:#?}");
    assert!(
        !lines.iter().any(|l| l.contains("no heartbeat")),
        "killed while starting: {lines:#?}"
    );
}

#[test]
fn an_engine_that_never_beats_is_restarted_after_the_grace() {
    let dir = tempfile::tempdir().unwrap();
    let engine = fake_engine(dir.path(), 60.0);
    let lines = supervise(
        &engine,
        &["--timeout-ms", "500", "--startup-grace-ms", "1000"],
        Duration::from_secs(3),
    );
    assert!(
        lines.iter().any(|l| l.contains("no heartbeat")),
        "a hung start must be restarted: {lines:#?}"
    );
}

#[test]
fn an_engine_that_stops_beating_is_restarted_after_the_heartbeat_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stops.sh");
    std::fs::write(
        &path,
        "#!/bin/sh\nfor i in 1 2 3 4 5; do echo HEARTBEAT $i; sleep 0.1; done\nsleep 60\n",
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    let lines = supervise(
        &path,
        &["--timeout-ms", "500", "--startup-grace-ms", "30000"],
        Duration::from_secs(3),
    );
    assert!(
        lines.iter().any(|l| l.contains("no heartbeat")),
        "a hang after the start must be restarted: {lines:#?}"
    );
}
