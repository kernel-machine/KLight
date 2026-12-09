//! End to end (SPEC §12.2, §14): kill the engine under the supervisor; the
//! restarted engine lists the crash report, gives its text with the signal and
//! a line of its log, and forgets it when it is deleted.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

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

fn http(port: u16, method: &str, path: &str) -> Option<(u16, String)> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut buf = String::new();
    s.read_to_string(&mut buf).ok()?;
    let status = buf.split_whitespace().nth(1)?.parse().ok()?;
    let body = buf.split_once("\r\n\r\n")?.1.to_owned();
    Some((status, body))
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
fn a_killed_engine_leaves_a_report_that_can_be_read_and_dismissed() {
    let engine = engine_binary();
    let dir = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut sup = Command::new(env!("CARGO_BIN_EXE_klight-supervisor"))
        .args(["--engine", engine.to_str().unwrap(), "--timeout-ms", "1500"])
        .args(["--crash-dir", dir.path().join("crashes").to_str().unwrap()])
        .arg("--")
        .args(["--show", dir.path().join("show.json").to_str().unwrap()])
        .args(["--bind", &format!("127.0.0.1:{port}")])
        .args(["--log-dir", dir.path().join("logs").to_str().unwrap()])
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

    let pid1 = rx.recv_timeout(Duration::from_secs(20)).unwrap();
    wait("the first engine", || http(port, "GET", "/api/health"));
    // Nothing has failed yet.
    assert_eq!(
        http(port, "GET", "/api/crash-reports").unwrap(),
        (200, "[]".to_owned())
    );

    Command::new("kill")
        .args(["-9", &pid1.to_string()])
        .status()
        .unwrap();
    let pid2 = rx.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_ne!(pid1, pid2);

    let list = wait("the report in the list", || {
        let (status, body) = http(port, "GET", "/api/crash-reports")?;
        let v: serde_json::Value = serde_json::from_str(&body).ok()?;
        (status == 200 && !v.as_array()?.is_empty()).then_some(v)
    });
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list[0]["kind"], "exit");
    let id = list[0]["id"].as_str().unwrap().to_owned();

    let (status, body) = http(port, "GET", &format!("/api/crash-reports/{id}")).unwrap();
    assert_eq!(status, 200, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    let text = v["text"].as_str().unwrap();
    assert!(text.contains("signal 9"), "{text}");
    // A line of the engine log (written when the first engine started).
    assert!(text.contains("starting (pid"), "{text}");
    assert!(v["issue_url"]
        .as_str()
        .unwrap()
        .starts_with("https://github.com/kernel-machine/KLight/issues/new?"));

    let (status, _) = http(port, "DELETE", &format!("/api/crash-reports/{id}")).unwrap();
    assert_eq!(status, 204);
    assert_eq!(
        http(port, "GET", "/api/crash-reports").unwrap(),
        (200, "[]".to_owned())
    );

    sup.kill().unwrap();
    let _ = sup.wait();
    Command::new("kill")
        .args(["-9", &pid2.to_string()])
        .status()
        .unwrap();
}
