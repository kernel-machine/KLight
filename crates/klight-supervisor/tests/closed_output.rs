//! The supervisor must keep the engine running when nobody reads its output
//! any more (the desktop app's reader stopped, an SSH session closed). Before
//! the fix, passing an engine line on to a closed stdout panicked the reader
//! thread: the heartbeats were no longer read and the engine was restarted
//! again and again; logging to a closed stderr killed the supervisor itself.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A stand-in engine that says something else than a heartbeat, then beats.
/// With `fail_first`, its first run fails at once (the supervisor logs it).
fn fake_engine(dir: &std::path::Path, fail_first: bool) -> std::path::PathBuf {
    let path = dir.join("chatty-engine.sh");
    let marker = dir.join("ran-once");
    let first = if fail_first {
        format!(
            "if [ ! -f '{m}' ]; then touch '{m}'; exit 1; fi\n",
            m = marker.display()
        )
    } else {
        String::new()
    };
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\n{first}while true; do echo PROGRESS fixtures 1 2; echo HEARTBEAT 1; sleep 0.1; done\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn stop(mut sup: Child, engine: &std::path::Path) {
    let _ = sup.kill();
    let _ = sup.wait();
    let _ = Command::new("pkill")
        .args(["-f", engine.to_str().unwrap()])
        .status();
}

#[test]
fn a_closed_stdout_does_not_make_the_engine_restart() {
    let dir = tempfile::tempdir().unwrap();
    let engine = fake_engine(dir.path(), false);
    let mut sup = Command::new(env!("CARGO_BIN_EXE_klight-supervisor"))
        .args(["--engine", engine.to_str().unwrap()])
        .args(["--timeout-ms", "500", "--startup-grace-ms", "1000"])
        .arg("--")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Nobody reads the output.
    drop(sup.stdout.take());
    let (tx, rx) = mpsc::channel::<String>();
    let stderr = sup.stderr.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });
    let start = Instant::now();
    let mut lines = Vec::new();
    while start.elapsed() < Duration::from_secs(3) {
        if let Ok(l) = rx.recv_timeout(Duration::from_millis(50)) {
            lines.push(l);
        }
    }
    stop(sup, &engine);
    let starts = lines.iter().filter(|l| l.contains("ENGINE_PID=")).count();
    assert_eq!(starts, 1, "the engine was restarted: {lines:#?}");
    assert!(!lines.iter().any(|l| l.contains("panicked")), "{lines:#?}");
}

#[test]
fn a_closed_stderr_does_not_stop_the_supervisor() {
    let dir = tempfile::tempdir().unwrap();
    // The failed first run makes the supervisor log, on a closed stderr.
    let engine = fake_engine(dir.path(), true);
    let mut sup = Command::new(env!("CARGO_BIN_EXE_klight-supervisor"))
        .args(["--engine", engine.to_str().unwrap()])
        .args(["--timeout-ms", "500", "--startup-grace-ms", "1000"])
        .arg("--")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(sup.stderr.take());
    std::thread::sleep(Duration::from_secs(2));
    let status = sup.try_wait().unwrap();
    stop(sup, &engine);
    assert_eq!(status, None, "the supervisor stopped");
    // It restarted the engine after the failed run, and it beats.
    assert!(dir.path().join("ran-once").exists());
}
