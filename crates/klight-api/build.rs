//! The KLight version has one source: `version` in `src-tauri/tauri.conf.json`,
//! the file the release workflow reads. It is passed to the code as
//! `KLIGHT_VERSION`, so the version shown to the user is the released one.

use std::error::Error;
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/tauri.conf.json");
    println!("cargo:rerun-if-changed={}", path.display());
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let config: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not valid JSON: {e}", path.display()))?;
    let version = config
        .get("version")
        .and_then(serde_json::Value::as_str)
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| format!("{} has no \"version\" string", path.display()))?;
    println!("cargo:rustc-env=KLIGHT_VERSION={version}");
    Ok(())
}
