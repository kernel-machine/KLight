//! The live fixture library: sources, precedence, user definitions saved and
//! deleted while running, and the HTTP endpoints with their permissions.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, RwLock};

use klight_api::{
    serve, ApiConfig, ApiHooks, LibraryError, LibrarySource, LiveLibrary, Permission, SystemStatus,
};
use klight_engine_core::{Engine, EngineConfig};
use klight_model::*;

const QXF: &str = r##"<?xml version="1.0"?>
<FixtureDefinition xmlns="http://www.qlcplus.org/FixtureDefinition">
 <Manufacturer>Acme</Manufacturer><Model>Par</Model><Type>Dimmer</Type>
 <Channel Name="Dimmer" Preset="IntensityMasterDimmer"/>
 <Mode Name="1ch"><Channel Number="0">Dimmer</Channel></Mode>
</FixtureDefinition>"##;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn user_def(model: &str, channels: usize) -> FixtureDefinition {
    let mut d = klight_fixtures::parse_qxf(QXF).unwrap();
    d.model = model.into();
    d.channels = (0..channels)
        .map(|i| ChannelDef {
            name: format!("c{i}"),
            attribute: Attribute::Other,
            byte: ChannelByte::Coarse,
            default: 0,
            capabilities: vec![],
        })
        .collect();
    d.modes = vec![ModeDef {
        name: "m".into(),
        channels: (0..u16::try_from(channels).unwrap()).collect(),
        heads: vec![],
        physical: None,
    }];
    d
}

struct Dirs {
    _root: tempfile::TempDir,
    fixtures: std::path::PathBuf,
    user: std::path::PathBuf,
}

fn dirs() -> Dirs {
    let root = tempfile::tempdir().unwrap();
    let fixtures = root.path().join("fixtures");
    let user = root.path().join("user");
    write(&fixtures.join("builtin.qxf"), QXF);
    write(
        &fixtures.join("qlcplus/Acme/Acme-Par.qxf"),
        &QXF.replace("<Channel Name=\"Dimmer\"", "<Channel Name=\"From QLC\"")
            .replace(">Dimmer</Channel>", ">From QLC</Channel>"),
    );
    write(
        &fixtures.join("qlcplus/Only/Only-Qlc.qxf"),
        &QXF.replace("Acme", "Only").replace("Par", "Qlc"),
    );
    Dirs {
        _root: root,
        fixtures,
        user,
    }
}

#[test]
fn builtin_wins_over_qlcplus_and_user_wins_over_both() {
    let d = dirs();
    let lib = LiveLibrary::load(std::slice::from_ref(&d.fixtures), Some(d.user.clone()));
    let entries = lib.entries();
    assert_eq!(entries.len(), 2);
    let par = entries.iter().find(|e| e.key == "Acme/Par").unwrap();
    assert_eq!(par.source, LibrarySource::Builtin);
    assert_eq!(lib.get("Acme/Par").unwrap().0.channels[0].name, "Dimmer");
    let only = entries.iter().find(|e| e.key == "Only/Qlc").unwrap();
    assert_eq!(only.source, LibrarySource::Qlcplus);

    lib.save_user("acme-par", user_def("Par", 3)).unwrap();
    let (def, source) = lib.get("Acme/Par").unwrap();
    assert_eq!(source, LibrarySource::User);
    assert_eq!(def.channels.len(), 3);
    assert_eq!(lib.entries().len(), 2, "same key: one entry");

    // Deleting the copy brings the original back, at once.
    lib.delete_user("acme-par").unwrap();
    assert_eq!(lib.get("Acme/Par").unwrap().1, LibrarySource::Builtin);
    assert!(!d.user.join("acme-par.json").exists());
}

#[test]
fn user_definitions_survive_a_restart_and_bad_files_are_never_half_loaded() {
    let d = dirs();
    let lib = LiveLibrary::load(std::slice::from_ref(&d.fixtures), Some(d.user.clone()));
    lib.save_user("acme-mine", user_def("Mine", 2)).unwrap();
    // A hand-edited file that fails the check, and one that is not JSON.
    let mut bad = user_def("Broken", 2);
    bad.modes.clear();
    write(
        &d.user.join("acme-broken.json"),
        &klight_fixtures::definition_to_json(&bad),
    );
    write(&d.user.join("junk.json"), "{nope");
    write(&d.user.join("Not An Id.json"), "{}");

    let again = LiveLibrary::load(std::slice::from_ref(&d.fixtures), Some(d.user.clone()));
    assert_eq!(again.get("Acme/Mine").unwrap().1, LibrarySource::User);
    assert!(again.get("Acme/Broken").is_none());
    assert_eq!(again.entries().len(), 3);
}

#[test]
fn a_refused_definition_writes_nothing() {
    let d = dirs();
    let lib = LiveLibrary::load(std::slice::from_ref(&d.fixtures), Some(d.user.clone()));
    let mut bad = user_def("Par", 2);
    bad.channels[1].name = bad.channels[0].name.clone();
    match lib.save_user("acme-par", bad) {
        Err(LibraryError::Invalid(issues)) => assert!(!issues.is_empty()),
        other => panic!("{other:?}"),
    }
    assert!(!d.user.exists() || std::fs::read_dir(&d.user).unwrap().next().is_none());
    assert_eq!(lib.get("Acme/Par").unwrap().1, LibrarySource::Builtin);
}

#[test]
fn ids_are_checked() {
    let d = dirs();
    let lib = LiveLibrary::load(std::slice::from_ref(&d.fixtures), Some(d.user.clone()));
    for bad in ["../x", "A", "", "a/b"] {
        assert!(matches!(
            lib.save_user(bad, user_def("Par", 1)),
            Err(LibraryError::BadId(_))
        ));
        assert!(matches!(lib.delete_user(bad), Err(LibraryError::BadId(_))));
    }
    assert!(matches!(
        lib.save_user("something-else", user_def("Par", 1)),
        Err(LibraryError::IdMismatch { .. })
    ));
    assert!(matches!(
        lib.delete_user("nothing"),
        Err(LibraryError::NotFound(_))
    ));
    // Two keys that derive the same id: the second is refused.
    let mut a = user_def("B C", 1);
    a.manufacturer = "A".into();
    let mut b = user_def("C", 1);
    b.manufacturer = "A B".into();
    lib.save_user("a-b-c", a).unwrap();
    assert!(matches!(
        lib.save_user("a-b-c", b),
        Err(LibraryError::IdTaken(_))
    ));
}

#[test]
fn without_a_user_directory_nothing_can_be_saved() {
    let lib = LiveLibrary::empty();
    assert!(matches!(
        lib.save_user("acme-par", user_def("Par", 1)),
        Err(LibraryError::NoUserDir)
    ));
}

// ------------------------------------------------------------------ HTTP

fn http(addr: std::net::SocketAddr, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(request.as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let status = out.split_whitespace().nth(1).unwrap().parse().unwrap();
    let body = out.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
    (status, body)
}

async fn start(library: Arc<LiveLibrary>, local: Permission) -> std::net::SocketAddr {
    start_with(library, local, Arc::default()).await
}

async fn start_with(
    library: Arc<LiveLibrary>,
    local: Permission,
    settings: Arc<klight_api::SettingsStore>,
) -> std::net::SocketAddr {
    let engine = Engine::new(Show::new("t"), EngineConfig::default());
    let shared = engine.shared();
    let (ctx, _crx) = crossbeam_channel::bounded(8);
    let (_rtx, rrx) = crossbeam_channel::bounded(8);
    let config = ApiConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        static_dir: None,
        tokens: vec![],
        local_permission: local,
        keep_backups: 1,
        transaction_lock: Arc::new(std::sync::Mutex::new(())),
        library,
        settings,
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

async fn call(
    addr: std::net::SocketAddr,
    method: &'static str,
    path: String,
    body: String,
) -> (u16, String) {
    tokio::task::spawn_blocking(move || http(addr, method, &path, &body))
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn endpoints_save_list_export_and_delete() {
    let d = dirs();
    let lib = Arc::new(LiveLibrary::load(
        std::slice::from_ref(&d.fixtures),
        Some(d.user.clone()),
    ));
    let addr = start(lib, Permission::Full).await;

    let (status, body) = call(addr, "GET", "/api/library".into(), String::new()).await;
    assert_eq!(status, 200);
    assert!(body.contains("\"source\":\"builtin\""), "{body}");
    assert!(body.contains("\"source\":\"qlcplus\""), "{body}");

    let def = serde_json::to_string(&user_def("Par", 3)).unwrap();
    let (status, body) = call(addr, "PUT", "/api/library/user/acme-par".into(), def).await;
    assert_eq!(status, 200, "{body}");
    let (_, body) = call(addr, "GET", "/api/library".into(), String::new()).await;
    assert!(body.contains("\"source\":\"user\""), "{body}");

    let (status, body) = call(
        addr,
        "GET",
        "/api/library/qxf?key=Acme/Par".into(),
        String::new(),
    )
    .await;
    assert_eq!(status, 200);
    assert!(body.contains("<Manufacturer>Acme</Manufacturer>"), "{body}");

    // A refused definition is a 400 with the issues, and nothing changes.
    let mut bad = user_def("Par", 3);
    bad.modes.clear();
    let (status, body) = call(
        addr,
        "PUT",
        "/api/library/user/acme-par".into(),
        serde_json::to_string(&bad).unwrap(),
    )
    .await;
    assert_eq!(status, 400);
    assert!(body.contains("\"severity\":\"error\""), "{body}");
    let (_, body) = call(
        addr,
        "GET",
        "/api/library/definition?key=Acme/Par".into(),
        String::new(),
    )
    .await;
    assert!(body.contains("\"modes\":[{"), "{body}");

    let (status, _) = call(
        addr,
        "DELETE",
        "/api/library/user/acme-par".into(),
        String::new(),
    )
    .await;
    assert_eq!(status, 204);
    let (status, _) = call(
        addr,
        "DELETE",
        "/api/library/user/acme-par".into(),
        String::new(),
    )
    .await;
    assert_eq!(status, 404);
    let (status, _) = call(
        addr,
        "GET",
        "/api/library/qxf?key=No/Such".into(),
        String::new(),
    )
    .await;
    assert_eq!(status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_local_full_permission_client_may_save_or_delete() {
    let d = dirs();
    let lib = Arc::new(LiveLibrary::load(
        std::slice::from_ref(&d.fixtures),
        Some(d.user.clone()),
    ));
    let addr = start(lib.clone(), Permission::ReadOnly).await;
    let def = serde_json::to_string(&user_def("Par", 3)).unwrap();
    let (status, _) = call(addr, "PUT", "/api/library/user/acme-par".into(), def).await;
    assert_eq!(status, 403);
    let (status, _) = call(
        addr,
        "DELETE",
        "/api/library/user/acme-par".into(),
        String::new(),
    )
    .await;
    assert_eq!(status, 403);
    // Reading stays open to every client.
    let (status, _) = call(addr, "GET", "/api/library".into(), String::new()).await;
    assert_eq!(status, 200);
    assert_eq!(lib.get("Acme/Par").unwrap().1, LibrarySource::Builtin);
}

/// The loading screen of the desktop app shows how far the library is read.
#[test]
fn loading_reports_its_progress_up_to_the_total() {
    let d = dirs();
    let mut seen = Vec::new();
    let lib = LiveLibrary::load_with_progress(
        std::slice::from_ref(&d.fixtures),
        Some(d.user.clone()),
        |done, total| seen.push((done, total)),
    );
    assert_eq!(lib.entries().len(), 2);
    assert_eq!(seen.first(), Some(&(0, 3)), "{seen:?}");
    assert_eq!(seen.last(), Some(&(3, 3)), "{seen:?}");
    assert!(seen.windows(2).all(|w| w[0].0 < w[1].0), "{seen:?}");
}

#[test]
fn the_settings_folder_is_merged_replaced_and_removed() {
    let d = dirs();
    let lib = LiveLibrary::load(std::slice::from_ref(&d.fixtures), None);
    let before = lib.len();
    let mine = d._root.path().join("mine");
    let other = QXF.replace("<Model>Par</Model>", "<Model>Strobe</Model>");
    write(&mine.join("Acme/strobe.qxf"), &other);
    write(&mine.join("par.qxf"), QXF);
    write(&mine.join("broken.qxf"), "<not a fixture");

    let report = lib.set_folder(Some(mine.clone())).unwrap();
    assert_eq!((report.found, report.rejected), (2, 1));
    // The new model is added; the same manufacturer/model as a builtin is replaced by the folder's.
    assert_eq!(lib.len(), before + 1);
    assert_eq!(lib.get("Acme/Strobe").unwrap().1, LibrarySource::Folder);
    assert_eq!(lib.get("Acme/Par").unwrap().1, LibrarySource::Folder);
    assert_eq!(lib.folder().path, Some(mine));

    // A new folder replaces what the previous one gave; none removes it all.
    let empty = d._root.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    lib.set_folder(Some(empty)).unwrap();
    assert!(lib.get("Acme/Strobe").is_none());
    assert_eq!(lib.get("Acme/Par").unwrap().1, LibrarySource::Builtin);
    lib.set_folder(None).unwrap();
    assert_eq!(lib.len(), before);
}

#[test]
fn a_folder_that_is_not_one_is_refused_and_changes_nothing() {
    let d = dirs();
    let lib = LiveLibrary::load(std::slice::from_ref(&d.fixtures), None);
    let mine = d._root.path().join("mine");
    write(
        &mine.join("strobe.qxf"),
        &QXF.replace("<Model>Par</Model>", "<Model>Strobe</Model>"),
    );
    lib.set_folder(Some(mine.clone())).unwrap();
    let err = lib
        .set_folder(Some(d._root.path().join("missing")))
        .unwrap_err();
    assert!(matches!(err, LibraryError::NotAFolder(_)));
    assert!(lib.get("Acme/Strobe").is_some());
    assert_eq!(lib.folder().path, Some(mine));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_settings_endpoint_applies_the_folder_and_keeps_it() {
    let d = dirs();
    let lib = Arc::new(LiveLibrary::load(std::slice::from_ref(&d.fixtures), None));
    let file = d._root.path().join("settings.json");
    let settings = Arc::new(klight_api::SettingsStore::load(&file));
    let addr = start_with(lib.clone(), Permission::Full, settings).await;
    let mine = d._root.path().join("mine");
    write(
        &mine.join("strobe.qxf"),
        &QXF.replace("<Model>Par</Model>", "<Model>Strobe</Model>"),
    );

    let (status, body) = call(addr, "GET", "/api/settings".into(), String::new()).await;
    assert_eq!(status, 200);
    assert!(body.contains("\"fixture_folder\":null"), "{body}");
    assert!(
        body.contains(&format!("\"version\":\"{}\"", klight_api::VERSION)),
        "{body}"
    );

    let put = serde_json::json!({ "fixture_folder": mine.display().to_string() }).to_string();
    let (status, body) = call(addr, "PUT", "/api/settings".into(), put).await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"found\":1"), "{body}");
    assert!(lib.get("Acme/Strobe").is_some());
    // Written for the next start.
    assert_eq!(
        klight_api::SettingsStore::load(&file).get().fixture_folder,
        Some(mine.display().to_string())
    );

    // A path that is not a folder is refused; the settings and the library stay.
    let bad = serde_json::json!({ "fixture_folder": "/no/such/folder" }).to_string();
    let (status, _) = call(addr, "PUT", "/api/settings".into(), bad).await;
    assert_eq!(status, 400);
    assert!(lib.get("Acme/Strobe").is_some());
    assert!(klight_api::SettingsStore::load(&file)
        .get()
        .fixture_folder
        .is_some());

    // Blank or null: no folder.
    let (status, _) = call(
        addr,
        "PUT",
        "/api/settings".into(),
        r#"{"fixture_folder":"  "}"#.into(),
    )
    .await;
    assert_eq!(status, 200);
    assert!(lib.get("Acme/Strobe").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_local_full_permission_client_may_change_the_settings() {
    let d = dirs();
    let lib = Arc::new(LiveLibrary::load(std::slice::from_ref(&d.fixtures), None));
    let addr = start(lib, Permission::ReadOnly).await;
    let (status, _) = call(
        addr,
        "PUT",
        "/api/settings".into(),
        r#"{"fixture_folder":null}"#.into(),
    )
    .await;
    assert_eq!(status, 403);
    let (status, _) = call(addr, "GET", "/api/settings".into(), String::new()).await;
    assert_eq!(status, 200);
}

fn strobe() -> String {
    QXF.replace("<Model>Par</Model>", "<Model>Strobe</Model>")
}

/// A folder that exists but cannot be listed is refused like a missing one:
/// the previous folder stays in use.
#[cfg(unix)]
#[test]
fn an_unreadable_folder_is_refused_and_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let d = dirs();
    let lib = LiveLibrary::load(std::slice::from_ref(&d.fixtures), None);
    let mine = d._root.path().join("mine");
    write(&mine.join("strobe.qxf"), &strobe());
    lib.set_folder(Some(mine.clone())).unwrap();
    let locked = d._root.path().join("locked");
    write(&locked.join("x.qxf"), QXF);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(&locked).is_ok() {
        return; // running as root: nothing is unreadable
    }
    let err = lib.set_folder(Some(locked.clone())).unwrap_err();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(err, LibraryError::FolderUnreadable(_)), "{err}");
    assert!(lib.get("Acme/Strobe").is_some());
    assert_eq!(lib.folder().path, Some(mine));
}

/// Two files of the same manufacturer/model: one definition, the first in
/// path order, and the other is counted as a duplicate.
#[test]
fn a_fixture_defined_twice_in_the_folder_counts_once() {
    let d = dirs();
    let lib = LiveLibrary::load(std::slice::from_ref(&d.fixtures), None);
    let mine = d._root.path().join("mine");
    write(&mine.join("a/par.qxf"), &strobe());
    let second = strobe()
        .replace("Name=\"Dimmer\"", "Name=\"Second\"")
        .replace(">Dimmer</Channel>", ">Second</Channel>");
    write(&mine.join("b/par.qxf"), &second);
    let report = lib.set_folder(Some(mine)).unwrap();
    assert_eq!((report.found, report.duplicates), (1, 1), "{report:?}");
    let (def, _) = lib.get("Acme/Strobe").unwrap();
    assert_eq!(def.channels[0].name, "Dimmer");
}

/// Deep folders are read; past the limit the subfolder is counted, not lost
/// in silence.
#[test]
fn deep_subfolders_are_read_and_too_deep_ones_are_counted() {
    let d = dirs();
    let lib = LiveLibrary::load(std::slice::from_ref(&d.fixtures), None);
    let mine = d._root.path().join("mine");
    write(&mine.join("1/2/3/4/5/6/strobe.qxf"), &strobe());
    write(&mine.join("1/2/3/4/5/6/7/8/9/10/par.qxf"), QXF);
    let report = lib.set_folder(Some(mine)).unwrap();
    assert_eq!(report.found, 1, "{report:?}");
    assert_eq!(report.skipped_folders, 1, "{report:?}");
    assert!(lib.get("Acme/Strobe").is_some());
}

/// At start the folder of the settings is read in the same progress as the
/// shipped library, so the loading screen never waits at 100%.
#[test]
fn the_folder_of_the_settings_counts_in_the_start_progress() {
    let d = dirs();
    let mine = d._root.path().join("mine");
    write(&mine.join("strobe.qxf"), &strobe());
    write(
        &mine.join("Acme/flood.qxf"),
        &QXF.replace("<Model>Par</Model>", "<Model>Flood</Model>"),
    );
    let mut seen = Vec::new();
    let lib = LiveLibrary::load_with_folder(
        std::slice::from_ref(&d.fixtures),
        None,
        Some(&mine),
        |done, total| seen.push((done, total)),
    );
    assert_eq!(seen.first(), Some(&(0, 5)), "{seen:?}");
    assert_eq!(seen.last(), Some(&(5, 5)), "{seen:?}");
    assert_eq!(lib.get("Acme/Strobe").unwrap().1, LibrarySource::Folder);
    assert_eq!(lib.folder().path, Some(mine));
    assert_eq!(lib.folder().error, None);
}

/// A folder of the settings that is gone at start (an unplugged drive) is
/// not in use, and the Settings screen is told why.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_missing_at_start_is_reported_in_the_settings() {
    let d = dirs();
    let gone = d._root.path().join("usb/fixtures");
    let lib = Arc::new(LiveLibrary::load_with_folder(
        std::slice::from_ref(&d.fixtures),
        None,
        Some(&gone),
        |_, _| {},
    ));
    assert_eq!(lib.folder().path, None);
    let file = d._root.path().join("settings.json");
    let settings = Arc::new(klight_api::SettingsStore::load(&file));
    settings
        .set(klight_api::AppSettings {
            fixture_folder: Some(gone.display().to_string()),
        })
        .unwrap();
    let addr = start_with(lib.clone(), Permission::Full, settings).await;
    let (status, body) = call(addr, "GET", "/api/settings".into(), String::new()).await;
    assert_eq!(status, 200);
    let view: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(
        view["folder_error"]
            .as_str()
            .unwrap()
            .contains("not a folder"),
        "{body}"
    );

    // Once the drive is back, sending the same folder reads it again.
    write(&gone.join("strobe.qxf"), &strobe());
    let put = serde_json::json!({ "fixture_folder": gone.display().to_string() }).to_string();
    let (status, body) = call(addr, "PUT", "/api/settings".into(), put).await;
    assert_eq!(status, 200, "{body}");
    let view: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(view["folder_error"], serde_json::Value::Null, "{body}");
    assert_eq!(view["folder"]["found"], 1, "{body}");
}

/// When the settings cannot be saved, the library keeps the folder it had:
/// the library and the saved settings never disagree.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_save_leaves_the_library_as_it_was() {
    let d = dirs();
    let lib = Arc::new(LiveLibrary::load(std::slice::from_ref(&d.fixtures), None));
    // The settings file is inside a regular file: it can never be written.
    let blocker = d._root.path().join("blocker");
    std::fs::write(&blocker, "").unwrap();
    let settings = Arc::new(klight_api::SettingsStore::load(
        &blocker.join("settings.json"),
    ));
    let addr = start_with(lib.clone(), Permission::Full, settings).await;
    let mine = d._root.path().join("mine");
    write(&mine.join("strobe.qxf"), &strobe());
    let put = serde_json::json!({ "fixture_folder": mine.display().to_string() }).to_string();
    let (status, _) = call(addr, "PUT", "/api/settings".into(), put).await;
    assert_eq!(status, 500);
    assert!(lib.get("Acme/Strobe").is_none());
    assert_eq!(lib.folder().path, None);
}

/// A relative path is saved absolute: the next start may run elsewhere.
#[tokio::test(flavor = "multi_thread")]
async fn a_relative_folder_is_saved_absolute() {
    let d = dirs();
    let lib = Arc::new(LiveLibrary::load(std::slice::from_ref(&d.fixtures), None));
    let file = d._root.path().join("settings.json");
    let settings = Arc::new(klight_api::SettingsStore::load(&file));
    let addr = start_with(lib.clone(), Permission::Full, settings).await;
    // Tests run from the crate's directory, which has `tests/`.
    let (status, body) = call(
        addr,
        "PUT",
        "/api/settings".into(),
        r#"{"fixture_folder":"tests"}"#.into(),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let saved = klight_api::SettingsStore::load(&file)
        .get()
        .fixture_folder
        .unwrap();
    assert!(Path::new(&saved).is_absolute(), "{saved}");
    assert_eq!(
        Path::new(&saved),
        std::env::current_dir().unwrap().join("tests")
    );
    assert_eq!(lib.folder().path, Some(Path::new(&saved).to_owned()));
}
