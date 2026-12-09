//! The web UI served by the engine. The desktop window and remote clients keep
//! what they fetch in their HTTP cache: the page that names the (hashed) script
//! files must always be revalidated, or an updated app keeps showing the old UI.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::io::{Read, Write};
use std::sync::{Arc, RwLock};

use klight_api::{serve, ApiConfig, ApiHooks, LiveLibrary, Permission, SystemStatus};
use klight_engine_core::{Engine, EngineConfig};
use klight_model::Show;

async fn start(ui: &std::path::Path) -> std::net::SocketAddr {
    let engine = Engine::new(Show::new("t"), EngineConfig::default());
    let shared = engine.shared();
    let (ctx, _crx) = crossbeam_channel::bounded(8);
    let (_rtx, rrx) = crossbeam_channel::bounded(8);
    let config = ApiConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        static_dir: Some(ui.to_path_buf()),
        tokens: vec![],
        local_permission: Permission::Full,
        keep_backups: 1,
        transaction_lock: Arc::new(std::sync::Mutex::new(())),
        library: Arc::new(LiveLibrary::empty()),
        settings: Arc::default(),
        show_path: Arc::new(RwLock::new("show.json".into())),
        startup_show_path: "show.json".into(),
        show_recovery: Arc::new(RwLock::new(None)),
        crash_dir: None,
        log_dir: None,
        crash_count: Arc::default(),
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
    let server = serve(config, shared, ctx, rrx, hooks).await.unwrap();
    let addr = server.local_addr;
    std::mem::forget(server);
    addr
}

/// The raw response head (status line and headers, lower-cased) of a GET.
fn head(addr: std::net::SocketAddr, path: &str) -> String {
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    s.write_all(request.as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out.split("\r\n\r\n")
        .next()
        .unwrap_or_default()
        .to_lowercase()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_page_is_revalidated_but_hashed_assets_are_not() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("assets")).unwrap();
    std::fs::write(root.path().join("index.html"), "<html></html>").unwrap();
    std::fs::write(root.path().join("assets/index-abc.js"), "//").unwrap();
    let addr = start(root.path()).await;

    // The page, asked for directly and through the fallback of a client-side route.
    for path in ["/", "/index.html", "/monitor"] {
        let (a, path) = (addr, path.to_owned());
        let head = tokio::task::spawn_blocking(move || head(a, &path))
            .await
            .unwrap();
        assert!(head.contains("cache-control: no-cache"), "{head}");
    }
    let script = tokio::task::spawn_blocking(move || head(addr, "/assets/index-abc.js"))
        .await
        .unwrap();
    assert!(!script.contains("cache-control"), "{script}");
}
