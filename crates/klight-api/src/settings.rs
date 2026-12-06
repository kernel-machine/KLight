//! The settings of the application itself (SPEC §12.1): global, so they do not
//! belong to any show. One JSON file, written atomically, read at start.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, RwLock};

use serde::{Deserialize, Serialize};

use crate::library::FolderReport;

/// What the user can set. New settings are added with a default, so an older
/// file keeps working.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct AppSettings {
    /// A folder with the user's own `.qxf` fixture definitions, merged with
    /// the built-in ones. None by default.
    pub fixture_folder: Option<String>,
}

/// The settings with what the engine knows about them (`GET /api/settings`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SettingsView {
    pub settings: AppSettings,
    /// What reading the fixture folder gave (zero without one).
    pub folder: FolderReport,
    /// Why the fixture folder of the settings is not in use: it could not be
    /// read at start (missing drive, removed folder). Reading it again clears it.
    pub folder_error: Option<String>,
    /// Whether the settings are saved for the next start.
    pub persistent: bool,
    /// The version of the engine, shown in the Settings screen.
    pub version: String,
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("cannot save the settings: {0}")]
    Io(String),
}

/// The settings in memory, and the file they are kept in (none: only in memory).
#[derive(Debug, Default)]
pub struct SettingsStore {
    path: Option<PathBuf>,
    current: RwLock<AppSettings>,
    /// Held through a whole change (read the folder, save, apply), so two
    /// changes at once cannot leave the library and the file disagreeing.
    change: Mutex<()>,
}

impl SettingsStore {
    /// Settings that are not saved (tests, and a run without a settings file).
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Reads `path`. A missing file is the default settings; a damaged one is
    /// reported in the log and replaced by the defaults, never fatal.
    pub fn load(path: &Path) -> Self {
        let current = match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!(
                    "settings {} are damaged ({e}); using the defaults",
                    path.display()
                );
                AppSettings::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => AppSettings::default(),
            Err(e) => {
                tracing::warn!("cannot read settings {}: {e}", path.display());
                AppSettings::default()
            }
        };
        Self {
            path: Some(path.to_owned()),
            current: RwLock::new(current),
            change: Mutex::default(),
        }
    }

    pub fn get(&self) -> AppSettings {
        self.current
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Taken for the whole of a change; see the field.
    pub fn change_lock(&self) -> MutexGuard<'_, ()> {
        self.change
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn persistent(&self) -> bool {
        self.path.is_some()
    }

    /// Saves `settings` and makes them the current ones. Nothing changes if
    /// the file cannot be written.
    pub fn set(&self, settings: AppSettings) -> Result<(), SettingsError> {
        if let Some(path) = &self.path {
            let text = serde_json::to_string_pretty(&settings)
                .map_err(|e| SettingsError::Io(e.to_string()))?;
            klight_persist::write_atomic(path, text.as_bytes())
                .map_err(|e| SettingsError::Io(e.to_string()))?;
        }
        *self
            .current
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = settings;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(SettingsStore::load(&path).get(), AppSettings::default());
        let store = SettingsStore::load(&path);
        let chosen = AppSettings {
            fixture_folder: Some("/home/x/fixtures".into()),
        };
        store.set(chosen.clone()).unwrap();
        assert_eq!(SettingsStore::load(&path).get(), chosen);
    }

    #[test]
    fn a_damaged_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(SettingsStore::load(&path).get(), AppSettings::default());
    }

    #[test]
    fn unknown_and_missing_fields_are_tolerated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"future_option": 3}"#).unwrap();
        assert_eq!(SettingsStore::load(&path).get(), AppSettings::default());
    }
}
