//! The fixture library the engine serves (SPEC §7.3): four sources with the
//! precedence user > folder > builtin > QLC+, user definitions that can be saved and
//! deleted while the engine runs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use klight_fixtures::{
    check_definition, definition_from_json, definition_to_json, has_errors, is_valid_user_id,
    parse_qxf, user_definition_id,
};
use klight_model::{DefinitionIssue, FixtureDefinition};
use serde::{Deserialize, Serialize};

use crate::protocol::LibraryEntry;

/// Where a definition comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum LibrarySource {
    /// Made by the user in KLight; wins over the others.
    User,
    /// A `.qxf` file of the folder the user chose in the settings; wins over
    /// the shipped definitions.
    Folder,
    /// The definitions shipped in `fixtures/`.
    Builtin,
    /// The QLC+ library downloaded into `fixtures/qlcplus`.
    Qlcplus,
}

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("the definition has errors")]
    Invalid(Vec<DefinitionIssue>),
    #[error("user fixtures are not enabled (no user fixtures directory)")]
    NoUserDir,
    #[error("the id '{0}' is not valid")]
    BadId(String),
    #[error(
        "the id '{expected}' does not match the manufacturer and model (it must be '{expected}')"
    )]
    IdMismatch { expected: String },
    #[error("the id '{0}' is already used by another manufacturer/model")]
    IdTaken(String),
    #[error("no user definition '{0}'")]
    NotFound(String),
    #[error("cannot write the definition: {0}")]
    Io(String),
    #[error("'{0}' is not a folder")]
    NotAFolder(String),
    #[error("cannot read the folder {0}")]
    FolderUnreadable(String),
}

/// What reading the user's fixture folder found. Every file or subfolder
/// that is not used is logged with its reason.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FolderReport {
    /// Definitions read from the folder (one per manufacturer/model).
    pub found: u32,
    /// `.qxf` files that cannot be read or are not valid definitions.
    pub rejected: u32,
    /// `.qxf` files of a manufacturer/model an earlier file of the folder
    /// (in path order) already defines.
    pub duplicates: u32,
    /// Subfolders not read: too deep or not readable.
    pub skipped_folders: u32,
}

/// The user's fixture folder as the library uses it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderState {
    /// The folder in use (none: no folder, or it could not be read at start).
    pub path: Option<PathBuf>,
    pub report: FolderReport,
    /// Why the folder of the settings could not be read at start; cleared by
    /// the next folder change.
    pub error: Option<String>,
}

/// A folder read and not applied yet (`LiveLibrary::read_folder`).
#[derive(Debug)]
pub struct FolderContent {
    dir: PathBuf,
    defs: BTreeMap<String, FixtureDefinition>,
    report: FolderReport,
}

impl FolderContent {
    pub fn report(&self) -> FolderReport {
        self.report
    }
}

/// The `.qxf` files of a folder, in path order, before they are read.
struct FolderFiles {
    dir: PathBuf,
    files: Vec<PathBuf>,
    skipped_folders: u32,
}

#[derive(Debug, Default)]
struct Slot {
    user: Option<(String, FixtureDefinition)>,
    folder: Option<FixtureDefinition>,
    builtin: Option<FixtureDefinition>,
    qlcplus: Option<FixtureDefinition>,
}

impl Slot {
    fn effective(&self) -> Option<(LibrarySource, &FixtureDefinition)> {
        if let Some((_, d)) = &self.user {
            Some((LibrarySource::User, d))
        } else if let Some(d) = &self.folder {
            Some((LibrarySource::Folder, d))
        } else if let Some(d) = &self.builtin {
            Some((LibrarySource::Builtin, d))
        } else {
            self.qlcplus.as_ref().map(|d| (LibrarySource::Qlcplus, d))
        }
    }
}

/// The library, updated live when user definitions change.
#[derive(Debug, Default)]
pub struct LiveLibrary {
    slots: RwLock<BTreeMap<String, Slot>>,
    user_dir: Option<PathBuf>,
    /// The folder of the settings and what reading it gave.
    folder: RwLock<FolderState>,
}

/// How many levels of subfolders are read (QLC+ keeps one folder per
/// manufacturer; deeper is a folder link loop or a mistake).
const MAX_DEPTH: usize = 8;

/// Collects `.qxf` files recursively and returns how many subfolders were
/// not read (each is logged).
fn qxf_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> u32 {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            tracing::warn!("fixture folder {} not readable: {e}", dir.display());
            return 1;
        }
    };
    let mut skipped = 0;
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(e) => {
                tracing::warn!("an entry of {} not readable: {e}", dir.display());
                skipped += 1;
                continue;
            }
        };
        if path.is_dir() {
            if depth < MAX_DEPTH {
                skipped += qxf_files(&path, depth + 1, out);
            } else {
                tracing::warn!(
                    "fixture folder {} skipped: more than {MAX_DEPTH} levels deep",
                    path.display()
                );
                skipped += 1;
            }
        } else if path.extension().is_some_and(|x| x == "qxf") {
            out.push(path);
        }
    }
    skipped
}

/// Lists the `.qxf` files of the user's folder; refuses a path that is not a
/// readable folder.
fn list_folder(dir: &Path) -> Result<FolderFiles, LibraryError> {
    if !dir.is_dir() {
        return Err(LibraryError::NotAFolder(dir.display().to_string()));
    }
    if let Err(e) = std::fs::read_dir(dir) {
        return Err(LibraryError::FolderUnreadable(format!(
            "{}: {e}",
            dir.display()
        )));
    }
    let mut files = Vec::new();
    let skipped_folders = qxf_files(dir, 0, &mut files);
    // Path order: when two files define the same fixture, the same one wins
    // on every run.
    files.sort();
    Ok(FolderFiles {
        dir: dir.to_owned(),
        files,
        skipped_folders,
    })
}

/// Reads the listed files, calling `tick` after each one.
fn read_listed(listed: FolderFiles, mut tick: impl FnMut()) -> FolderContent {
    let mut defs: BTreeMap<String, FixtureDefinition> = BTreeMap::new();
    let mut report = FolderReport {
        skipped_folders: listed.skipped_folders,
        ..FolderReport::default()
    };
    for path in listed.files {
        match std::fs::read_to_string(&path).map(|t| parse_qxf(&t)) {
            Ok(Ok(def)) => match defs.entry(def.key().0) {
                std::collections::btree_map::Entry::Occupied(e) => {
                    report.duplicates += 1;
                    tracing::warn!(
                        "fixture {} skipped: {} is already defined by another file of the folder",
                        path.display(),
                        e.key()
                    );
                }
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(def);
                }
            },
            Ok(Err(e)) => {
                report.rejected += 1;
                tracing::warn!("fixture {} rejected: {e}", path.display());
            }
            Err(e) => {
                report.rejected += 1;
                tracing::warn!("cannot read {}: {e}", path.display());
            }
        }
        tick();
    }
    report.found = u32::try_from(defs.len()).unwrap_or(u32::MAX);
    FolderContent {
        dir: listed.dir,
        defs,
        report,
    }
}

fn source_of(path: &Path) -> LibrarySource {
    if path.components().any(|c| c.as_os_str() == "qlcplus") {
        LibrarySource::Qlcplus
    } else {
        LibrarySource::Builtin
    }
}

impl LiveLibrary {
    /// A library with no definitions and no user directory.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Loads `.qxf` files from `dirs` (a path with a `qlcplus` folder in it is
    /// a QLC+ definition, the others are builtin) and the user definitions
    /// from `user_dir`. Files that fail are logged and skipped.
    pub fn load(dirs: &[PathBuf], user_dir: Option<PathBuf>) -> Self {
        Self::load_with_progress(dirs, user_dir, |_, _| {})
    }

    /// `load`, telling `progress` how many `.qxf` files of the total have
    /// been read: once with 0 before the first, then after each one.
    pub fn load_with_progress(
        dirs: &[PathBuf],
        user_dir: Option<PathBuf>,
        progress: impl FnMut(usize, usize),
    ) -> Self {
        Self::load_with_folder(dirs, user_dir, None, progress)
    }

    /// `load_with_progress`, then the user's fixture folder of the settings,
    /// whose files count in the progress. A folder that cannot be read is
    /// logged and kept in `folder().error`; the rest loads as usual.
    pub fn load_with_folder(
        dirs: &[PathBuf],
        user_dir: Option<PathBuf>,
        folder: Option<&Path>,
        mut progress: impl FnMut(usize, usize),
    ) -> Self {
        let lib = Self {
            slots: RwLock::default(),
            user_dir,
            folder: RwLock::default(),
        };
        let mut files = Vec::new();
        for dir in dirs {
            qxf_files(dir, 0, &mut files);
        }
        let folder = folder.map(list_folder);
        let in_folder = match &folder {
            Some(Ok(listed)) => listed.files.len(),
            _ => 0,
        };
        let mut rejected = 0usize;
        let total = files.len() + in_folder;
        let builtin_total = files.len();
        progress(0, total);
        {
            let mut slots = lib.write();
            for (done, path) in (1..).zip(files) {
                match std::fs::read_to_string(&path).map(|t| parse_qxf(&t)) {
                    Ok(Ok(def)) => {
                        let slot = slots.entry(def.key().0).or_default();
                        match source_of(&path) {
                            LibrarySource::Qlcplus => slot.qlcplus = Some(def),
                            _ => slot.builtin = Some(def),
                        }
                    }
                    Ok(Err(e)) => {
                        rejected += 1;
                        tracing::warn!("fixture {} rejected: {e}", path.display());
                    }
                    Err(e) => tracing::warn!("cannot read {}: {e}", path.display()),
                }
                progress(done, total);
            }
            if let Some(dir) = &lib.user_dir {
                rejected += load_user_dir(dir, &mut slots);
            }
        }
        tracing::info!(
            "fixture library: {} definitions ({rejected} rejected)",
            lib.len()
        );
        match folder {
            None => {}
            Some(Ok(listed)) => {
                let mut done = builtin_total;
                let content = read_listed(listed, || {
                    done += 1;
                    progress(done, total);
                });
                lib.apply_folder(Some(content));
            }
            Some(Err(e)) => {
                tracing::warn!("fixture folder of the settings not used: {e}");
                lib.folder_write().error = Some(e.to_string());
            }
        }
        lib
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, BTreeMap<String, Slot>> {
        self.slots
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, BTreeMap<String, Slot>> {
        self.slots
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn len(&self) -> usize {
        self.read().len()
    }

    pub fn is_empty(&self) -> bool {
        self.read().is_empty()
    }

    /// Reads the `.qxf` files of `dir` (the user's folder of the settings)
    /// without touching the library: `apply_folder` makes them used. A path
    /// that is not a readable folder is refused.
    pub fn read_folder(dir: &Path) -> Result<FolderContent, LibraryError> {
        Ok(read_listed(list_folder(dir)?, || {}))
    }

    /// Makes the definitions of `content` those of the source `Folder`,
    /// replacing what the previous folder gave; `None` removes them. The
    /// files were read before, so readers are never held up by the disk.
    pub fn apply_folder(&self, content: Option<FolderContent>) -> FolderReport {
        let (dir, defs, report) = match content {
            Some(c) => (Some(c.dir), c.defs, c.report),
            None => (None, BTreeMap::new(), FolderReport::default()),
        };
        {
            let mut slots = self.write();
            for slot in slots.values_mut() {
                slot.folder = None;
            }
            for (key, def) in defs {
                slots.entry(key).or_default().folder = Some(def);
            }
            slots.retain(|_, s| {
                s.user.is_some() || s.folder.is_some() || s.builtin.is_some() || s.qlcplus.is_some()
            });
        }
        *self.folder_write() = FolderState {
            path: dir,
            report,
            error: None,
        };
        tracing::info!(
            "user fixture folder: {} definitions ({} rejected, {} duplicates, {} subfolders skipped)",
            report.found,
            report.rejected,
            report.duplicates,
            report.skipped_folders
        );
        report
    }

    /// `read_folder` then `apply_folder`. A folder that cannot be read leaves
    /// the library as it was.
    pub fn set_folder(&self, dir: Option<PathBuf>) -> Result<FolderReport, LibraryError> {
        let content = dir.as_deref().map(Self::read_folder).transpose()?;
        Ok(self.apply_folder(content))
    }

    /// The folder in use and what it gave.
    pub fn folder(&self) -> FolderState {
        self.folder
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn folder_write(&self) -> std::sync::RwLockWriteGuard<'_, FolderState> {
        self.folder
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether user definitions can be saved.
    pub fn user_enabled(&self) -> bool {
        self.user_dir.is_some()
    }

    /// The winning definition of every key, sorted by manufacturer then model.
    pub fn entries(&self) -> Vec<LibraryEntry> {
        let mut out: Vec<LibraryEntry> = self
            .read()
            .values()
            .filter_map(Slot::effective)
            .map(|(source, d)| LibraryEntry::of(d, source))
            .collect();
        out.sort_by_cached_key(|e| (e.manufacturer.to_lowercase(), e.model.to_lowercase()));
        out
    }

    /// The winning definitions (for tests and tools).
    pub fn definitions(&self) -> Vec<FixtureDefinition> {
        self.read()
            .values()
            .filter_map(|s| s.effective().map(|(_, d)| d.clone()))
            .collect()
    }

    /// The winning definition of `key` (`manufacturer/model`) and its source.
    pub fn get(&self, key: &str) -> Option<(FixtureDefinition, LibrarySource)> {
        self.read()
            .get(key)
            .and_then(Slot::effective)
            .map(|(s, d)| (d.clone(), s))
    }

    /// The id of the user definition of `key`, if there is one.
    pub fn user_id(&self, key: &str) -> Option<String> {
        self.read()
            .get(key)
            .and_then(|s| s.user.as_ref().map(|(id, _)| id.clone()))
    }

    fn user_path(&self, id: &str) -> Result<PathBuf, LibraryError> {
        let dir = self.user_dir.as_ref().ok_or(LibraryError::NoUserDir)?;
        if !is_valid_user_id(id) {
            return Err(LibraryError::BadId(id.to_owned()));
        }
        Ok(dir.join(format!("{id}.json")))
    }

    /// Checks and saves a user definition, then makes it the winner of its
    /// key at once. Nothing is written if the check finds errors. Returns the
    /// warnings.
    pub fn save_user(
        &self,
        id: &str,
        def: FixtureDefinition,
    ) -> Result<Vec<DefinitionIssue>, LibraryError> {
        let path = self.user_path(id)?;
        let issues = check_definition(&def);
        if has_errors(&issues) {
            return Err(LibraryError::Invalid(issues));
        }
        let expected = user_definition_id(&def.manufacturer, &def.model)
            .ok_or_else(|| LibraryError::BadId(id.to_owned()))?;
        if expected != id {
            return Err(LibraryError::IdMismatch { expected });
        }
        let key = def.key().0;
        let mut slots = self.write();
        if slots
            .iter()
            .any(|(k, s)| *k != key && s.user.as_ref().is_some_and(|(i, _)| i == id))
        {
            return Err(LibraryError::IdTaken(id.to_owned()));
        }
        klight_persist::write_atomic(&path, definition_to_json(&def).as_bytes())
            .map_err(|e| LibraryError::Io(e.to_string()))?;
        slots.entry(key).or_default().user = Some((id.to_owned(), def));
        Ok(issues
            .into_iter()
            .filter(|i| i.severity == klight_model::IssueSeverity::Warning)
            .collect())
    }

    /// Deletes a user definition; the definition it hid (if any) is back.
    pub fn delete_user(&self, id: &str) -> Result<(), LibraryError> {
        let path = self.user_path(id)?;
        let mut slots = self.write();
        let key = slots
            .iter()
            .find(|(_, s)| s.user.as_ref().is_some_and(|(i, _)| i == id))
            .map(|(k, _)| k.clone())
            .ok_or_else(|| LibraryError::NotFound(id.to_owned()))?;
        std::fs::remove_file(&path).map_err(|e| LibraryError::Io(e.to_string()))?;
        let empty = slots.get_mut(&key).is_some_and(|s| {
            s.user = None;
            s.folder.is_none() && s.builtin.is_none() && s.qlcplus.is_none()
        });
        if empty {
            slots.remove(&key);
        }
        Ok(())
    }
}

/// Loads the user definitions of a directory into `slots`; returns how many
/// files were rejected (each is logged with its reason, never half-loaded).
fn load_user_dir(dir: &Path, slots: &mut BTreeMap<String, Slot>) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0; // not created yet: nothing saved so far
    };
    let mut rejected = 0;
    for e in entries.flatten() {
        let path = e.path();
        let Some(id) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".json"))
            .filter(|id| is_valid_user_id(id))
            .map(str::to_owned)
        else {
            continue;
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                rejected += 1;
                tracing::warn!("cannot read {}: {e}", path.display());
                continue;
            }
        };
        match definition_from_json(&text) {
            Ok((def, _)) => {
                let key = def.key().0;
                slots.entry(key).or_default().user = Some((id, def));
            }
            Err(e) => {
                rejected += 1;
                tracing::warn!("user fixture {} rejected: {e}", path.display());
            }
        }
    }
    rejected
}
