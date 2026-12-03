// The system's file dialogs for show files.
//
// The shell only asks the user for a path; the engine opens, checks and
// writes the file through its API, exactly as for a path typed by hand.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};

/// The extension a show file is saved with.
const SHOW_EXTENSION: &str = ".klight.json";

/// A path chosen in the save dialog.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct SaveTarget {
    pub path: String,
    /// True when the dialog itself asked whether to replace this exact file
    /// (every system dialog does), so the UI does not ask a second time. False
    /// when the shell added the extension: that file was never shown to the user.
    pub replace_confirmed: bool,
}

/// Adds `.klight.json` to a name typed without a JSON extension, so the file is
/// found again by the open dialog's filter.
pub fn with_show_extension(path: PathBuf) -> (PathBuf, bool) {
    let has_json = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"));
    if has_json {
        return (path, false);
    }
    let mut named = path.into_os_string();
    named.push(SHOW_EXTENSION);
    (PathBuf::from(named), true)
}

fn dialog(
    window: &tauri::WebviewWindow,
    title: &str,
    directory: Option<&str>,
) -> FileDialogBuilder<tauri::Wry> {
    let mut builder = window
        .dialog()
        .file()
        .set_parent(window)
        .set_title(title)
        .add_filter("KLight show", &["json"]);
    // A directory that no longer exists is left out: the dialog then starts where
    // the system decides instead of failing.
    if let Some(directory) = directory.map(Path::new).filter(|d| d.is_dir()) {
        builder = builder.set_directory(directory);
    }
    builder
}

fn into_string(path: PathBuf) -> Result<String, String> {
    path.into_os_string().into_string().map_err(|path| {
        format!(
            "the path {} is not valid Unicode",
            PathBuf::from(path).display()
        )
    })
}

/// Asks which show file to open. `None` when the user cancels.
pub async fn pick_to_open(
    window: tauri::WebviewWindow,
    directory: Option<String>,
) -> Result<Option<String>, String> {
    let builder = dialog(&window, "Open show", directory.as_deref());
    // The blocking call must not run on the main thread, which draws the dialog.
    let picked = tauri::async_runtime::spawn_blocking(move || builder.blocking_pick_file())
        .await
        .map_err(|e| e.to_string())?;
    match picked {
        None => Ok(None),
        Some(file) => into_string(file.into_path().map_err(|e| e.to_string())?).map(Some),
    }
}

/// Asks where to save a show file. `None` when the user cancels.
pub async fn pick_to_save(
    window: tauri::WebviewWindow,
    title: String,
    directory: Option<String>,
    file_name: Option<String>,
) -> Result<Option<SaveTarget>, String> {
    let mut builder = dialog(&window, &title, directory.as_deref());
    if let Some(name) = file_name.filter(|n| !n.trim().is_empty()) {
        builder = builder.set_file_name(name);
    }
    let picked = tauri::async_runtime::spawn_blocking(move || builder.blocking_save_file())
        .await
        .map_err(|e| e.to_string())?;
    let Some(file) = picked else {
        return Ok(None);
    };
    let (path, added) = with_show_extension(file.into_path().map_err(|e| e.to_string())?);
    // With the extension added the dialog confirmed nothing about this file;
    // when it does not exist there is nothing to confirm.
    let replace_confirmed = !added || !path.exists();
    Ok(Some(SaveTarget {
        path: into_string(path)?,
        replace_confirmed,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_json_name() {
        let (path, added) = with_show_extension(PathBuf::from("/shows/club.klight.json"));
        assert_eq!(path, PathBuf::from("/shows/club.klight.json"));
        assert!(!added);
        let (path, added) = with_show_extension(PathBuf::from("/shows/club.JSON"));
        assert_eq!(path, PathBuf::from("/shows/club.JSON"));
        assert!(!added);
    }

    #[test]
    fn adds_the_show_extension_to_a_bare_name() {
        let (path, added) = with_show_extension(PathBuf::from("/shows/club"));
        assert_eq!(path, PathBuf::from("/shows/club.klight.json"));
        assert!(added);
        // A dot in the name is not a JSON extension.
        let (path, added) = with_show_extension(PathBuf::from("/shows/club v2.1"));
        assert_eq!(path, PathBuf::from("/shows/club v2.1.klight.json"));
        assert!(added);
    }
}
