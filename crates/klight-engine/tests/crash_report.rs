//! A panic in the engine leaves a crash record (SPEC §12.2). The triggers
//! (`KLIGHT_TEST_PANIC`) exist in debug builds only, which is what `cargo test`
//! builds.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use klight_persist::crash::{list_records, CrashKind};

fn spawn(dir: &std::path::Path, port: u16, mode: &str) -> Child {
    Command::new(env!("CARGO_BIN_EXE_klight-engine"))
        .arg("--show")
        .arg(dir.join("show.json"))
        .args(["--bind", &format!("127.0.0.1:{port}")])
        .arg("--fixtures")
        .arg(dir)
        .arg("--profiles")
        .arg(dir)
        .arg("--crash-dir")
        .arg(dir.join("crashes"))
        .env("KLIGHT_TEST_PANIC", mode)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn wait_for<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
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
fn a_panic_in_a_thread_leaves_a_record_and_the_engine_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let mut engine = spawn(dir.path(), port, "thread");
    let crashes = dir.path().join("crashes");
    let record = wait_for("the panic record", || {
        list_records(&crashes).into_iter().next()
    });
    assert_eq!(record.kind, CrashKind::Panic);
    assert_eq!(record.thread.as_deref(), Some("klight-test"));
    assert!(record
        .message
        .as_deref()
        .unwrap()
        .contains("test panic in a thread"));
    assert!(record.location.as_deref().unwrap().contains("crash.rs"));
    assert!(record.backtrace.is_some());
    // The engine keeps running: the API still answers.
    std::thread::sleep(Duration::from_millis(500));
    assert!(engine.try_wait().unwrap().is_none(), "the engine exited");
    wait_for("the API", || {
        std::net::TcpStream::connect(("127.0.0.1", port)).ok()
    });
    let _ = engine.kill();
    let _ = engine.wait();
}

#[test]
fn a_panic_in_the_main_thread_ends_the_process_with_a_record() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = spawn(dir.path(), free_port(), "main");
    let status = wait_for("the exit", || engine.try_wait().unwrap());
    assert!(!status.success());
    let records = list_records(&dir.path().join("crashes"));
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].kind, CrashKind::Panic);
    assert!(records[0]
        .message
        .as_deref()
        .unwrap()
        .contains("main thread"));
}
