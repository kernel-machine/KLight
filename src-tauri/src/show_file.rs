// Show files of the desktop shell: the `.klight` extension the installer
// associates with the app, and the show a launch asks for. Kept free of any
// Tauri type so that the workspace tests
// (`crates/klight-engine/tests/desktop_bundle.rs`) can include and check it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Extension of a show file, without the dot. Must match
/// `bundle.fileAssociations` in `tauri.conf.json`.
pub const SHOW_EXTENSION: &str = "klight";

/// Show the app opens when nothing else is asked for.
const DEFAULT_SHOW: &str = "show.klight";
/// What it was called before the extension changed: still used where it exists.
const LEGACY_SHOW: &str = "show.klight.json";

/// The show file a command line asks to open (what the system passes when a
/// `.klight` file is opened with the app): the first argument with that
/// extension. The program name is not an argument.
pub fn show_in_args<I: IntoIterator<Item = OsString>>(args: I) -> Option<PathBuf> {
    args.into_iter()
        .map(PathBuf::from)
        .find(|p| is_show_file(p))
}

/// `path` made absolute against `cwd`, the directory the launch was made from:
/// the engine runs elsewhere and would resolve a relative path differently.
pub fn absolute(path: PathBuf, cwd: &Path) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    }
}

fn is_show_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(SHOW_EXTENSION))
}

/// The show the app starts with: `show.klight` in its data directory, or the
/// older `show.klight.json` when that is the one the user has.
pub fn default_show(data: &Path) -> PathBuf {
    let current = data.join(DEFAULT_SHOW);
    let legacy = data.join(LEGACY_SHOW);
    if !current.exists() && legacy.exists() {
        legacy
    } else {
        current
    }
}
