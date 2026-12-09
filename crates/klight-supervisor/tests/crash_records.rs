//! A killed or frozen engine leaves a crash record (SPEC §12.2), and the
//! supervisor hands its `--crash-dir` to the engine.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use klight_persist::crash::{list_records, read_context, CrashKind};

fn engine_binary() -> PathBuf {
    let sup = PathBuf::from(env!("CARGO_BIN_EXE_klight-supervisor"));
    let engine = sup.with_file_name("klight-engine");
    let status = Command::new(env!("CARGO"))
        .args(["build", "-p", "klight-engine"])
        .status()
        .expect("cargo build");
    assert!(status.success());
    engine
}

fn wait<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "timeout: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_killed_and_a_frozen_engine_each_leave_a_record() {
    let engine = engine_binary();
    let dir = tempfile::tempdir().unwrap();
    let crashes = dir.path().join("crashes");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut sup = Command::new(env!("CARGO_BIN_EXE_klight-supervisor"))
        .args(["--engine", engine.to_str().unwrap(), "--timeout-ms", "1500"])
        .args(["--crash-dir", crashes.to_str().unwrap(), "--"])
        .args(["--show", dir.path().join("show.json").to_str().unwrap()])
        .args(["--bind", &format!("127.0.0.1:{port}")])
        .args(["--fixtures", dir.path().to_str().unwrap()])
        .args(["--profiles", dir.path().to_str().unwrap()])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (tx, rx) = mpsc::channel::<u32>();
    let stderr = sup.stderr.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if let Some(pid) = line.split("ENGINE_PID=").nth(1) {
                let _ = tx.send(pid.trim().parse().unwrap());
            }
        }
    });
    let signal = |sig: &str, pid: u32| {
        Command::new("kill")
            .args([sig, &pid.to_string()])
            .status()
            .unwrap();
    };

    let pid1 = rx.recv_timeout(Duration::from_secs(20)).unwrap();
    wait("the API", || {
        std::net::TcpStream::connect(("127.0.0.1", port)).ok()
    });
    // The engine tells what it is doing before it dies.
    wait("the engine's context", || read_context(&crashes, pid1));
    signal("-9", pid1);
    let pid2 = rx.recv_timeout(Duration::from_secs(20)).unwrap();
    let records = list_records(&crashes);
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].kind, CrashKind::Exit);
    assert_eq!(records[0].pid, pid1);
    assert!(records[0].exit.as_deref().unwrap().contains("signal 9"));
    let context = records[0].context.as_ref().expect("context in the record");
    assert_eq!(context.fixtures, 0);
    assert!(!context.sandbox);

    // The restarted engine gets the same directory from the supervisor: the
    // pid of a frozen one is then written in a hang record.
    wait("the API", || {
        std::net::TcpStream::connect(("127.0.0.1", port)).ok()
    });
    signal("-STOP", pid2);
    let pid3 = rx.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_ne!(pid2, pid3);
    let hang = wait("a hang record", || {
        list_records(&crashes)
            .into_iter()
            .find(|r| r.kind == CrashKind::Hang)
    });
    assert_eq!(hang.pid, pid2);
    assert!(hang.silent_ms.unwrap() >= 1500);

    sup.kill().unwrap();
    let _ = sup.wait();
    signal("-9", pid3);
}

/// An engine ended by a panic gives one report: the panic, with the exit.
#[test]
fn a_panic_that_ends_the_engine_is_one_record() {
    let engine = engine_binary();
    let dir = tempfile::tempdir().unwrap();
    let crashes = dir.path().join("crashes");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut sup = Command::new(env!("CARGO_BIN_EXE_klight-supervisor"))
        .args(["--engine", engine.to_str().unwrap()])
        .args(["--crash-dir", crashes.to_str().unwrap(), "--"])
        .args(["--show", dir.path().join("show.json").to_str().unwrap()])
        .args(["--bind", &format!("127.0.0.1:{port}")])
        .args(["--fixtures", dir.path().to_str().unwrap()])
        .args(["--profiles", dir.path().to_str().unwrap()])
        .env("KLIGHT_TEST_PANIC", "main")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (tx, rx) = mpsc::channel::<u32>();
    let stderr = sup.stderr.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if let Some(pid) = line.split("ENGINE_PID=").nth(1) {
                let _ = tx.send(pid.trim().parse().unwrap());
            }
        }
    });
    let pid1 = rx.recv_timeout(Duration::from_secs(20)).unwrap();
    // The second engine starts after the record of the first is written.
    let _pid2 = rx.recv_timeout(Duration::from_secs(20)).unwrap();
    sup.kill().unwrap();
    let _ = sup.wait();
    let first: Vec<_> = list_records(&crashes)
        .into_iter()
        .filter(|r| r.pid == pid1)
        .collect();
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(first[0].kind, CrashKind::Panic);
    assert_eq!(
        first[0].message.as_deref(),
        Some("test panic in the main thread")
    );
    assert!(
        first[0].exit.as_deref().unwrap().contains("101"),
        "{:?}",
        first[0].exit
    );
    assert!(first[0].run_ms.is_some());
}
