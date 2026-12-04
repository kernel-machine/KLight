//! Global inputs (MIDI, OS2L): mappings stored in the show, soft
//! takeover, learn, controller profiles and feedback.

pub mod check;
mod dj;
pub mod feedback;
pub mod hold;
#[cfg(feature = "link")]
mod link;
pub mod manager;
pub mod mapping;
pub mod midi;
pub mod os2l;
mod os2l_server;
pub mod user;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Whether this build has the Ableton Link driver.
pub const LINK_AVAILABLE: bool = cfg!(feature = "link");

pub use feedback::{
    Behavior, ButtonFeedback, ButtonLight, ControllerProfile, FeedbackTime, FeedbackTracker, Look,
    ProfileKind, WidgetState,
};
pub use hold::LearnHold;
pub use manager::{
    profile_changes, validate_probe, InputDeviceStatus, InputHost, InputManager, Learned,
    LinkStatus, ProfileChange, PROBE_TIMEOUT,
};
pub use mapping::{InputEvent, Mapper, SoftTakeover, Waiting};

/// One profile file and what loading it gave.
#[derive(Debug)]
pub struct LoadedProfile {
    pub path: PathBuf,
    /// File name without extension.
    pub id: String,
    pub result: Result<ControllerProfile, String>,
}

fn file_id(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The files with `extension` of a directory (or the one file given), sorted by name.
fn profile_files(path: &Path, extension: &str) -> Vec<PathBuf> {
    if path.is_file() {
        return vec![path.to_owned()];
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == extension))
        .collect();
    files.sort();
    files
}

/// Every `*.toml` profile of a directory (or one file), with the reason for
/// each file that was rejected.
pub fn load_profiles_checked(path: &Path) -> Vec<LoadedProfile> {
    profile_files(path, "toml")
        .into_iter()
        .map(|p| LoadedProfile {
            id: file_id(&p),
            result: std::fs::read_to_string(&p)
                .map_err(|e| e.to_string())
                .and_then(|t| ControllerProfile::from_toml(&t).map_err(|e| e.to_string())),
            path: p,
        })
        .collect()
}

/// Every QLC+ input profile (`*.qxi`) of a directory (or one file). A
/// controller without any feedback is `Ok(None)`.
pub fn load_qxi_profiles_checked(
    path: &Path,
) -> Vec<(PathBuf, String, Result<Option<ControllerProfile>, String>)> {
    profile_files(path, "qxi")
        .into_iter()
        .map(|p| {
            let result = std::fs::read_to_string(&p)
                .map_err(|e| e.to_string())
                .and_then(|t| klight_fixtures::parse_qxi(&t).map_err(|e| e.to_string()))
                .map(|def| ControllerProfile::from_qxi(&def));
            (file_id(&p), p, result)
        })
        .map(|(id, p, r)| (p, id, r))
        .collect()
}

/// Loads every QLC+ input profile (`*.qxi`) of a directory, keyed by file
/// name without extension. Controllers without any feedback, and files that
/// cannot be read or parsed, are skipped.
pub fn load_qxi_profiles(dir: &Path) -> BTreeMap<String, ControllerProfile> {
    let mut out = BTreeMap::new();
    for (path, id, result) in load_qxi_profiles_checked(dir) {
        match result {
            Ok(Some(p)) => {
                out.insert(id, p);
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("input profile {} rejected: {e}", path.display()),
        }
    }
    out
}

/// Loads every `*.toml` profile of a directory (invalid files are logged and skipped).
pub fn load_profiles(dir: &Path) -> BTreeMap<String, ControllerProfile> {
    let mut out = BTreeMap::new();
    for l in load_profiles_checked(dir) {
        match l.result {
            Ok(p) => {
                out.insert(l.id, p);
            }
            Err(e) => tracing::warn!("controller profile {} rejected: {e}", l.path.display()),
        }
    }
    out
}

/// Where a profile comes from; a later one replaces an earlier one with the same id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProfileOrigin {
    /// Converted from a QLC+ input profile (`.qxi`).
    Qlcplus,
    /// Shipped with KLight (`profiles/controllers`).
    Builtin,
    /// Made by the user (the user profiles directory).
    User,
}

/// Every profile the engine offers, and where each comes from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProfileSet {
    pub profiles: BTreeMap<String, ControllerProfile>,
    pub origins: BTreeMap<String, ProfileOrigin>,
}

impl ProfileSet {
    /// Adds `profiles`, replacing any with the same id.
    pub fn extend(&mut self, origin: ProfileOrigin, profiles: BTreeMap<String, ControllerProfile>) {
        for (id, p) in profiles {
            self.origins.insert(id.clone(), origin);
            self.profiles.insert(id, p);
        }
    }

    /// QLC+ profiles, then shipped ones, then the user's: the last one wins.
    pub fn load(qlcplus: &Path, builtin: &Path, user: Option<&Path>) -> Self {
        let mut set = Self::default();
        set.extend(ProfileOrigin::Qlcplus, load_qxi_profiles(qlcplus));
        set.extend(ProfileOrigin::Builtin, load_profiles(builtin));
        if let Some(dir) = user {
            set.extend(ProfileOrigin::User, load_profiles(dir));
        }
        set
    }
}
