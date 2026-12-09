// The command line the desktop shell gives to the supervisor and, through it,
// to the engine. Kept free of any Tauri type so that the workspace tests
// (`crates/klight-engine/tests/desktop_bundle.rs`) can include and check it.

use std::ffi::OsString;
use std::path::Path;

/// Where the bundle puts the QLC+ input profiles, relative to the resource
/// directory. Must match `bundle.resources` in `tauri.conf.json`.
pub const QLCPLUS_PROFILES_DIR: &str = "qlcplus-profiles";

/// Arguments after `klight-supervisor --engine <engine>`: the supervisor's own
/// `--` separator, then the engine's arguments.
pub fn engine_args(resources: &Path, data: &Path, show: &Path, logs: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "--".into(),
        "--show".into(),
        show.into(),
        "--restore".into(),
    ];
    args.extend(["--bind".into(), "0.0.0.0:9400".into()]);
    for (flag, dir) in [
        ("--ui", resources.join("ui")),
        ("--fixtures", resources.join("fixtures")),
        ("--profiles", resources.join("profiles")),
        ("--qlcplus-profiles", resources.join(QLCPLUS_PROFILES_DIR)),
    ] {
        args.push(flag.into());
        args.push(dir.into());
    }
    // What the software keeps about each show (backups, runtime state) lives
    // with the app's data, so only the show file is left in the user's folder.
    args.push("--state-dir".into());
    args.push(data.join("state").into());
    // The user's own fixtures and controller profiles live with the rest of their data.
    args.push("--user-fixtures".into());
    args.push(data.join("fixtures").into());
    args.push("--user-profiles".into());
    args.push(data.join("profiles").into());
    // The application's own settings: global, so not in any show.
    args.push("--settings".into());
    args.push(data.join("settings.json").into());
    args.push("--log-dir".into());
    args.push(logs.into());
    args
}

/// The supervisor's own arguments, before the `--` that starts the engine's:
/// where crash records go (SPEC §12.2). The supervisor passes it on to the
/// engine, so the one folder serves both.
pub fn supervisor_args(data: &Path) -> Vec<OsString> {
    vec!["--crash-dir".into(), data.join("crashes").into()]
}
