//! The crash report endpoints (SPEC §12.2): local full-permission only, list,
//! read, download, delete, and refused ids.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::io::{Read, Write};
use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};

use klight_api::{serve, ApiConfig, ApiHooks, CrashTally, LiveLibrary, Permission, SystemStatus};
use klight_engine_core::{Engine, EngineConfig};
use klight_model::Show;
use klight_persist::crash::{write_record, CrashKind, CrashRecord};

struct Reply {
    status: u16,
    headers: String,
    body: String,
}

fn http(addr: std::net::SocketAddr, method: &str, path: &str) -> Reply {
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    let request = format!("{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    s.write_all(request.as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let status = out.split_whitespace().nth(1).unwrap().parse().unwrap();
    let (headers, body) = out.split_once("\r\n\r\n").unwrap_or((&out, ""));
    Reply {
        status,
        headers: headers.to_owned(),
        body: body.to_owned(),
    }
}

async fn call(addr: std::net::SocketAddr, method: &'static str, path: String) -> Reply {
    tokio::task::spawn_blocking(move || http(addr, method, &path))
        .await
        .unwrap()
}

struct Setup {
    addr: std::net::SocketAddr,
    crashes: std::path::PathBuf,
    count: Arc<CrashTally>,
    _dir: tempfile::TempDir,
}

async fn start(local: Permission, with_dir: bool) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let crashes = dir.path().join("crashes");
    let logs = dir.path().join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(
        logs.join("klight-engine.log.2026-01-01"),
        "line one\nline two\n",
    )
    .unwrap();
    let count = Arc::new(CrashTally::default());
    let engine = Engine::new(Show::new("t"), EngineConfig::default());
    let (ctx, _crx) = crossbeam_channel::bounded(8);
    let (_rtx, rrx) = crossbeam_channel::bounded(8);
    let config = ApiConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        static_dir: None,
        tokens: vec![],
        local_permission: local,
        keep_backups: 1,
        transaction_lock: Arc::new(std::sync::Mutex::new(())),
        library: Arc::new(LiveLibrary::empty()),
        settings: Arc::default(),
        show_path: Arc::new(RwLock::new("show.json".into())),
        startup_show_path: "show.json".into(),
        show_recovery: Arc::new(RwLock::new(None)),
        crash_dir: with_dir.then(|| crashes.clone()),
        log_dir: Some(logs),
        crashes: count.clone(),
    };
    let hooks = ApiHooks {
        status: Arc::new(SystemStatus::default),
        midi_in: None,
        key_in: None,
        learn: None,
        ports: None,
        artnet_nodes: None,
        input_profiles: None,
        user_profiles: None,
        probe: None,
        probe_end: None,
        takeovers: None,
        sandbox: None,
    };
    let server = serve(config, engine.shared(), ctx, rrx, hooks)
        .await
        .unwrap();
    let addr = server.local_addr;
    std::mem::forget(server);
    Setup {
        addr,
        crashes,
        count,
        _dir: dir,
    }
}

fn seed(dir: &std::path::Path, at_ms: u64) -> String {
    let mut r = CrashRecord::new(CrashKind::Exit, at_ms, 7, 100, "1.0.0");
    r.exit = Some("signal 9 (SIGKILL)".into());
    write_record(dir, &r).unwrap();
    r.id
}

#[tokio::test(flavor = "multi_thread")]
async fn list_read_download_and_delete() {
    let s = start(Permission::Full, true).await;
    let now = klight_persist::crash::now_ms();
    let old = seed(&s.crashes, now - 10);
    let new = seed(&s.crashes, now);

    let list = call(s.addr, "GET", "/api/crash-reports".into()).await;
    assert_eq!(list.status, 200);
    let v: serde_json::Value = serde_json::from_str(&list.body).unwrap();
    assert_eq!(v[0]["id"], new.as_str(), "newest first: {v}");
    assert_eq!(v[1]["id"], old.as_str());
    assert_eq!(v[0]["kind"], "exit");
    assert!(v[0].get("backtrace").is_none());
    // The same failure twice: one signature, for the UI to group them.
    assert_eq!(v[0]["signature"].as_str().unwrap().len(), 8);
    assert_eq!(v[0]["signature"], v[1]["signature"]);

    let one = call(s.addr, "GET", format!("/api/crash-reports/{new}")).await;
    assert_eq!(one.status, 200);
    let v: serde_json::Value = serde_json::from_str(&one.body).unwrap();
    let text = v["text"].as_str().unwrap();
    assert!(text.contains("signal 9 (SIGKILL)"), "{text}");
    assert!(text.contains("line two"), "{text}");
    assert!(v["issue_url"]
        .as_str()
        .unwrap()
        .starts_with("https://github.com/kernel-machine/KLight/issues/new?"));

    let dl = call(s.addr, "GET", format!("/api/crash-reports/{new}/download")).await;
    assert_eq!(dl.status, 200);
    let h = dl.headers.to_lowercase();
    assert!(h.contains("content-type: text/plain; charset=utf-8"), "{h}");
    assert!(
        h.contains(&format!(
            "content-disposition: attachment; filename=\"klight-crash-{new}.txt\""
        )),
        "{h}"
    );
    assert_eq!(dl.body, text);

    s.count.count.store(2, Ordering::Relaxed);
    let del = call(s.addr, "DELETE", format!("/api/crash-reports/{old}")).await;
    assert_eq!(del.status, 204);
    assert_eq!(s.count.count.load(Ordering::Relaxed), 1);
    // The newest record is left: its time is what the UI compares.
    let newest: u64 = new.split('-').next().unwrap().parse().unwrap();
    assert_eq!(s.count.latest_ms.load(Ordering::Relaxed), newest);
    let again = call(s.addr, "DELETE", format!("/api/crash-reports/{old}")).await;
    assert_eq!(again.status, 404);
    let all = call(s.addr, "DELETE", "/api/crash-reports".into()).await;
    assert_eq!(all.status, 204);
    assert_eq!(s.count.count.load(Ordering::Relaxed), 0);
    assert_eq!(s.count.latest_ms.load(Ordering::Relaxed), 0);
    let list = call(s.addr, "GET", "/api/crash-reports".into()).await;
    assert_eq!(list.body.trim(), "[]");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_or_limited_client_is_refused() {
    // The loopback client has only playback permission here: like a remote one.
    let s = start(Permission::PlaybackOnly, true).await;
    let id = seed(&s.crashes, 1);
    for (method, path) in [
        ("GET", "/api/crash-reports".to_owned()),
        ("GET", format!("/api/crash-reports/{id}")),
        ("GET", format!("/api/crash-reports/{id}/download")),
        ("DELETE", format!("/api/crash-reports/{id}")),
        ("DELETE", "/api/crash-reports".to_owned()),
    ] {
        let r = call(s.addr, method, path.clone()).await;
        assert_eq!(r.status, 403, "{method} {path}");
    }
    assert!(klight_persist::crash::read_record(&s.crashes, &id).is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_id_that_leaves_the_folder_is_refused() {
    let s = start(Permission::Full, true).await;
    seed(&s.crashes, 1);
    for bad in ["..%2Fx", "a.b", "UPPER", "%2e%2e"] {
        let r = call(s.addr, "GET", format!("/api/crash-reports/{bad}")).await;
        assert_eq!(r.status, 400, "{bad}");
        let r = call(s.addr, "DELETE", format!("/api/crash-reports/{bad}")).await;
        assert_eq!(r.status, 400, "{bad}");
    }
    let r = call(s.addr, "GET", "/api/crash-reports/123-4-5".into()).await;
    assert_eq!(r.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_crash_dir_there_are_no_reports() {
    let s = start(Permission::Full, false).await;
    let r = call(s.addr, "GET", "/api/crash-reports".into()).await;
    assert_eq!(r.status, 404);
}
