//! A computer that goes to sleep stops the supervisor and the engine
//! together. On Windows the monotonic clock goes on counting while asleep, so
//! on waking up the supervisor saw minutes without a heartbeat and killed a
//! healthy engine ("no heartbeat for 169271 ms" with a 3 s timeout, a hang
//! crash report and a gap in the output), whenever it ran before the engine
//! had sent its first beat after the wake-up.
//!
//! Here the sleep is a SIGSTOP of both processes, longer than the timeout;
//! the supervisor is woken first, the engine a moment later.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn signal(sig: &str, pid: &str) {
    let ok = Command::new("kill")
        .args([sig, pid])
        .status()
        .unwrap()
        .success();
    assert!(ok, "kill {sig} {pid} failed");
}

#[test]
fn a_system_sleep_does_not_get_a_healthy_engine_killed() {
    let dir = tempfile::tempdir().unwrap();
    let engine = dir.path().join("beating.sh");
    std::fs::write(
        &engine,
        "#!/bin/sh\nwhile true; do echo HEARTBEAT 1; sleep 0.1; done\n",
    )
    .unwrap();
    std::fs::set_permissions(&engine, std::fs::Permissions::from_mode(0o755)).unwrap();

    let mut sup = Command::new(env!("CARGO_BIN_EXE_klight-supervisor"))
        .args(["--engine", engine.to_str().unwrap()])
        .args(["--timeout-ms", "1000", "--startup-grace-ms", "10000"])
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
    let mut lines = Vec::new();
    let engine_pid = loop {
        let line = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        lines.push(line.clone());
        if let Some(pid) = line.split("ENGINE_PID=").nth(1) {
            break pid.trim().to_owned();
        }
    };
    let sup_pid = sup.id().to_string();
    // Beating for a while, so the timeout (not the grace) applies.
    std::thread::sleep(Duration::from_millis(500));

    signal("-STOP", &sup_pid);
    signal("-STOP", &engine_pid);
    std::thread::sleep(Duration::from_secs(3));
    signal("-CONT", &sup_pid);
    std::thread::sleep(Duration::from_millis(200));
    // Already gone if the supervisor killed it on waking up.
    let _ = Command::new("kill").args(["-CONT", &engine_pid]).status();

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        if let Ok(l) = rx.recv_timeout(Duration::from_millis(50)) {
            lines.push(l);
        }
    }
    sup.kill().unwrap();
    let _ = sup.wait();
    let _ = Command::new("pkill")
        .args(["-f", engine.to_str().unwrap()])
        .status();

    assert!(
        !lines.iter().any(|l| l.contains("no heartbeat")),
        "a healthy engine was killed after a sleep: {lines:#?}"
    );
}
