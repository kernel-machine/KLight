//! Persistence of shows and runtime state.
//!
//! * Show files are JSON with a `schema_version` and explicit migrations.
//! * Writes are atomic: temp file → fsync → rename → fsync of the directory.
//! * Every save rotates the previous N versions into a `backups` folder; with a
//!   state directory (see [`set_state_dir`]) it is kept there, one folder per
//!   show, otherwise beside the show as `<name>.backups/`.
//! * Loading never panics; a damaged file falls back to the newest valid backup.

pub mod autosave;
pub mod crash;
pub mod migrate;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use klight_model::{RuntimeState, SandboxLog, Show};

pub use autosave::{AutosaveConfig, AutosaveStatus, Autosaver};

/// Refuse files larger than this (a show is a few MB at most).
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum PersistError {
    #[error("I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid JSON: {0}")]
    Json(String),
    #[error("unsupported schema version {found} (this build supports up to {supported})")]
    UnsupportedVersion { found: u64, supported: u32 },
    #[error("migration from version {from} failed: {reason}")]
    Migration { from: u64, reason: String },
    #[error("file too large ({0} bytes)")]
    TooLarge(u64),
    #[error("no valid show found: {0}")]
    NothingValid(String),
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> PersistError + '_ {
    move |source| PersistError::Io {
        path: path.to_owned(),
        source,
    }
}

/// Parses show bytes, migrating older schema versions.
pub fn parse_show_bytes(bytes: &[u8]) -> Result<Show, PersistError> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(PersistError::TooLarge(bytes.len() as u64));
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| PersistError::Json(e.to_string()))?;
    let value = migrate::migrate_to_current(value)?;
    serde_json::from_value(value).map_err(|e| PersistError::Json(e.to_string()))
}

pub fn serialize_show(show: &Show) -> Result<Vec<u8>, PersistError> {
    let mut v = serde_json::to_vec_pretty(show).map_err(|e| PersistError::Json(e.to_string()))?;
    v.push(b'\n');
    Ok(v)
}

fn read_limited(path: &Path) -> Result<Vec<u8>, PersistError> {
    let meta = fs::metadata(path).map_err(io_err(path))?;
    if meta.len() > MAX_FILE_BYTES {
        return Err(PersistError::TooLarge(meta.len()));
    }
    fs::read(path).map_err(io_err(path))
}

/// Writes `bytes` to `path` atomically. Never overwrites in place.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), PersistError> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(io_err(dir))?;
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "show".into());
    let tmp = dir.join(format!(".{file_name}.tmp-{}", std::process::id()));
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)
            .map_err(io_err(&tmp))?;
        f.write_all(bytes).map_err(io_err(&tmp))?;
        f.sync_all().map_err(io_err(&tmp))?;
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(PersistError::Io {
            path: path.to_owned(),
            source: e,
        });
    }
    sync_dir(dir);
    Ok(())
}

/// fsync of the directory so the rename itself is durable (Unix only; on
/// Windows directories cannot be opened this way and NTFS journals renames).
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    {
        match fs::File::open(dir).and_then(|d| d.sync_all()) {
            Ok(()) => {}
            Err(e) => tracing::warn!("fsync of {} failed: {e}", dir.display()),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
}

static STATE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Keeps what the software writes about a show besides the show file itself
/// (its backups, runtime state and sandbox log) under `dir`, in one folder per
/// show, instead of beside the show file. Call it once at startup, before any
/// show is loaded or saved. Returns `false` if a state directory was already
/// set (the first one stays).
///
/// Without it those files sit beside the show as `<name>.backups/`,
/// `<name>.runtime.json` and `<name>.sandbox.json`.
pub fn set_state_dir(dir: PathBuf) -> bool {
    STATE_DIR.set(dir).is_ok()
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "show".into())
}

/// The folder of a show inside the state directory: its file name, to
/// recognise it, and a hash of its full path, to tell apart two shows with the
/// same file name. Stable across runs (the hash is FNV-1a, not `std`'s).
fn show_state_dir(root: &Path, show_path: &Path) -> PathBuf {
    // Not `canonicalize`: it needs the file to exist, and the folder must not
    // change when a new show is first saved.
    let full = std::path::absolute(show_path).unwrap_or_else(|_| show_path.to_owned());
    let key = full.to_string_lossy();
    // Windows paths do not tell upper from lower case.
    #[cfg(windows)]
    let key = key.to_lowercase();
    let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    let name: String = file_name_of(&full)
        .chars()
        .take(48)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    root.join(format!("{name}-{hash:016x}"))
}

/// Where a file of a show that is not the show file lives: in its folder of
/// the state directory under `inside`, or beside the show with `beside` added
/// to the show's file name.
fn sidecar(show_path: &Path, inside: &str, beside: &str) -> PathBuf {
    match STATE_DIR.get() {
        Some(root) => show_state_dir(root, show_path).join(inside),
        None => show_path.with_file_name(format!("{}{beside}", file_name_of(show_path))),
    }
}

pub fn backup_dir(path: &Path) -> PathBuf {
    sidecar(path, "backups", ".backups")
}

/// Path of the small pointer used by the supervisor to reopen a Save As show
/// after restarting the engine.
pub fn active_show_path_file(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "show".into());
    path.with_file_name(format!("{name}.active"))
}

pub fn save_active_show_path(base: &Path, active: &Path) -> Result<(), PersistError> {
    write_atomic(
        &active_show_path_file(base),
        active.to_string_lossy().as_bytes(),
    )
}

pub fn load_active_show_path(base: &Path) -> Result<Option<PathBuf>, PersistError> {
    let pointer = active_show_path_file(base);
    match fs::metadata(&pointer) {
        Ok(metadata) if metadata.len() > 4096 => {
            return Err(PersistError::TooLarge(metadata.len()))
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(PersistError::Io {
                path: pointer,
                source: error,
            })
        }
    }
    let bytes = read_limited(&pointer)?;
    let path = String::from_utf8(bytes).map_err(|error| PersistError::Json(error.to_string()))?;
    if path.trim().is_empty() {
        return Err(PersistError::Json("active show path is empty".into()));
    }
    Ok(Some(PathBuf::from(path)))
}

fn backup_path(path: &Path, n: usize) -> PathBuf {
    backup_dir(path).join(format!("{n:03}.json"))
}

/// Existing backups, newest first. A number missing (a rotation cut short)
/// does not hide the backups after it.
pub fn list_backups(path: &Path) -> Vec<PathBuf> {
    let dir = backup_dir(path);
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            tracing::warn!("cannot list the backups in {}: {e}", dir.display());
            return Vec::new();
        }
    };
    let mut numbers: Vec<usize> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| backup_number(&entry.file_name().to_string_lossy()))
        .collect();
    numbers.sort_unstable();
    numbers.into_iter().map(|n| backup_path(path, n)).collect()
}

/// `n` for a backup named as [`backup_path`] names it (`007.json`).
fn backup_number(name: &str) -> Option<usize> {
    let digits = name.strip_suffix(".json")?;
    if digits.len() != 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|n| (1..=999).contains(n))
}

/// Copies the version of the show on disk aside, to become the newest backup
/// once the new version is saved (see [`commit_backup`]). `None`: nothing to
/// keep (no backups wanted, or no show on disk yet).
fn stage_backup(path: &Path, keep: usize) -> Result<Option<PathBuf>, PersistError> {
    if keep == 0 || !path.exists() {
        return Ok(None);
    }
    let dir = backup_dir(path);
    fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    let bytes = read_limited(path)?;
    let staged = dir.join(".next.json.tmp");
    write_atomic(&staged, &bytes)?;
    Ok(Some(staged))
}

/// Rotates the backups (001 is the newest, at most `keep`) and makes the
/// staged copy the newest. Cut short, it leaves a gap in the numbers, which
/// [`list_backups`] steps over.
fn commit_backup(path: &Path, keep: usize, staged: &Path) -> Result<(), PersistError> {
    let r = rotate_into(path, keep, staged);
    sync_dir(&backup_dir(path));
    r
}

fn rotate_into(path: &Path, keep: usize, staged: &Path) -> Result<(), PersistError> {
    let oldest = backup_path(path, keep);
    if oldest.exists() {
        fs::remove_file(&oldest).map_err(io_err(&oldest))?;
    }
    for n in (1..keep).rev() {
        let from = backup_path(path, n);
        if from.exists() {
            let to = backup_path(path, n + 1);
            fs::rename(&from, &to).map_err(io_err(&from))?;
        }
    }
    let newest = backup_path(path, 1);
    fs::rename(staged, &newest).map_err(io_err(staged))
}

/// Saves a show atomically, keeping `keep_backups` previous versions.
///
/// The backups rotate only once the new version is saved: a save that fails
/// leaves them as they were. Autosave retries a failed save many times a
/// second, and rotating at each attempt pushed the older versions out with
/// copies of the same file.
pub fn save_show(path: &Path, show: &Show, keep_backups: usize) -> Result<(), PersistError> {
    let bytes = serialize_show(show)?;
    // A backup problem must not prevent saving the show itself.
    let staged = stage_backup(path, keep_backups).unwrap_or_else(|e| {
        tracing::warn!("cannot keep a backup of the show: {e}");
        None
    });
    if let Err(e) = write_atomic(path, &bytes) {
        if let Some(staged) = staged {
            if let Err(rm) = fs::remove_file(&staged) {
                tracing::warn!("cannot remove {}: {rm}", staged.display());
            }
        }
        return Err(e);
    }
    if let Some(staged) = staged {
        if let Err(e) = commit_backup(path, keep_backups, &staged) {
            tracing::warn!("backup rotation failed: {e}");
        }
    }
    Ok(())
}

#[derive(Debug)]
pub struct LoadedShow {
    pub show: Show,
    /// Set when the main file was damaged and a backup was used instead.
    pub from_backup: Option<PathBuf>,
    pub problems: Vec<String>,
}

/// Loads a show; if the file is damaged, tries backups from newest to oldest.
pub fn load_show(path: &Path) -> Result<LoadedShow, PersistError> {
    let mut problems = Vec::new();
    match read_limited(path).and_then(|b| parse_show_bytes(&b)) {
        Ok(show) => {
            return Ok(LoadedShow {
                show,
                from_backup: None,
                problems,
            })
        }
        Err(e) => problems.push(format!("{}: {e}", path.display())),
    }
    for b in list_backups(path) {
        match read_limited(&b).and_then(|bytes| parse_show_bytes(&bytes)) {
            Ok(show) => {
                tracing::warn!("show file damaged, using backup {}", b.display());
                return Ok(LoadedShow {
                    show,
                    from_backup: Some(b),
                    problems,
                });
            }
            Err(e) => problems.push(format!("{}: {e}", b.display())),
        }
    }
    Err(PersistError::NothingValid(problems.join("; ")))
}

/// Path of the runtime state file of a show.
pub fn runtime_path(show_path: &Path) -> PathBuf {
    sidecar(show_path, "runtime.json", ".runtime.json")
}

pub fn save_runtime(path: &Path, state: &RuntimeState) -> Result<(), PersistError> {
    // The focus of the areas is not saved (SPEC): every area starts whole.
    let mut saved = state.clone();
    saved.area_focus.clear();
    let bytes = serde_json::to_vec(&saved).map_err(|e| PersistError::Json(e.to_string()))?;
    write_atomic(path, &bytes)
}

pub fn load_runtime(path: &Path) -> Result<RuntimeState, PersistError> {
    let bytes = read_limited(path)?;
    serde_json::from_slice(&bytes).map_err(|e| PersistError::Json(e.to_string()))
}

/// Where the command log of a sandbox is kept (SPEC §8.5, §12): its own file,
/// never in the show file.
pub fn sandbox_path(show_path: &Path) -> PathBuf {
    sidecar(show_path, "sandbox.json", ".sandbox.json")
}

pub fn save_sandbox_log(path: &Path, log: &SandboxLog) -> Result<(), PersistError> {
    let bytes = serde_json::to_vec(log).map_err(|e| PersistError::Json(e.to_string()))?;
    write_atomic(path, &bytes)
}

/// The saved log, if there is one: `Ok(None)` when no sandbox was left open.
pub fn load_sandbox_log(path: &Path) -> Result<Option<SandboxLog>, PersistError> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = read_limited(path)?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|e| PersistError::Json(e.to_string()))
}

/// Forgets the saved log (the sandbox was committed, discarded or dropped).
pub fn remove_sandbox_log(path: &Path) {
    if let Err(e) = fs::remove_file(path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!("cannot remove {}: {e}", path.display());
        }
    }
}
