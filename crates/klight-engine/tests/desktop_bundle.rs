//! The desktop shell (`src-tauri`, not part of the workspace) must bundle and
//! pass to the engine everything the engine loads from disk. These tests read
//! its sources, so they run in the workspace without building Tauri.
#![allow(clippy::unwrap_used)]

#[path = "../../../src-tauri/src/engine_args.rs"]
mod engine_args;

use std::ffi::OsString;
use std::path::Path;

fn value_of(args: &[OsString], flag: &str) -> Option<OsString> {
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1).cloned()
}

fn tauri_config() -> serde_json::Value {
    let text = include_str!("../../../src-tauri/tauri.conf.json");
    serde_json::from_str(text).unwrap()
}

#[test]
fn engine_gets_the_qlcplus_profiles_from_the_bundle() {
    let res = Path::new("/res");
    let args = engine_args::engine_args(
        res,
        Path::new("/d"),
        Path::new("/d/show.json"),
        Path::new("/d/logs"),
    );
    assert_eq!(
        value_of(&args, "--qlcplus-profiles"),
        Some(res.join("qlcplus-profiles").into())
    );
    assert_eq!(
        value_of(&args, "--profiles"),
        Some(res.join("profiles").into())
    );
}

#[test]
fn the_bundle_contains_the_qlcplus_profiles() {
    let cfg = tauri_config();
    let resources = cfg["bundle"]["resources"].as_object().unwrap();
    assert_eq!(
        resources
            .get("../profiles/qlcplus/")
            .and_then(|v| v.as_str()),
        Some(format!("{}/", engine_args::QLCPLUS_PROFILES_DIR).as_str())
    );
}
