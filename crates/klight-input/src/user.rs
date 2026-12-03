//! User profiles: TOML files in the user profiles directory, written and
//! removed on behalf of the UI. Everything goes through `from_toml`, so a
//! profile made in the UI is checked exactly like one written by hand.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::feedback::{ControllerProfile, ProfileError};

/// Longest id: it becomes a file name.
const MAX_ID_LEN: usize = 64;

/// An id is lowercase letters, digits and `-`: never a path.
pub fn valid_profile_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[derive(Debug, thiserror::Error)]
pub enum UserProfileError {
    #[error("a profile id is 1 to {MAX_ID_LEN} characters of a-z, 0-9 and -")]
    BadId,
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error("{0}")]
    Io(String),
}

fn file_of(dir: &Path, id: &str) -> Result<PathBuf, UserProfileError> {
    if valid_profile_id(id) {
        Ok(dir.join(format!("{id}.toml")))
    } else {
        Err(UserProfileError::BadId)
    }
}

impl ControllerProfile {
    /// A profile from the JSON a client sent, checked like a TOML file: it is
    /// written to TOML and read back, so a profile that would not load from its
    /// file is refused here.
    pub fn from_json(value: serde_json::Value) -> Result<Self, ProfileError> {
        let p: ControllerProfile =
            serde_json::from_value(value).map_err(|e| ProfileError::Invalid(e.to_string()))?;
        ControllerProfile::from_toml(&p.to_toml()?)
    }
}

/// Validates `value` and writes it as `<dir>/<id>.toml`, atomically.
pub fn save_user_profile(
    dir: &Path,
    id: &str,
    value: serde_json::Value,
) -> Result<ControllerProfile, UserProfileError> {
    let path = file_of(dir, id)?;
    let profile = ControllerProfile::from_json(value)?;
    let text = profile.to_toml()?;
    let io = |e: std::io::Error| UserProfileError::Io(format!("{}: {e}", path.display()));
    std::fs::create_dir_all(dir).map_err(io)?;
    let tmp = dir.join(format!(".{id}.toml.tmp"));
    let written = std::fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(text.as_bytes())?;
        f.sync_all()
    });
    if let Err(e) = written.and_then(|()| std::fs::rename(&tmp, &path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(io(e));
    }
    Ok(profile)
}

/// Removes `<dir>/<id>.toml`; `false` when there was none.
pub fn delete_user_profile(dir: &Path, id: &str) -> Result<bool, UserProfileError> {
    let path = file_of(dir, id)?;
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(UserProfileError::Io(format!("{}: {e}", path.display()))),
    }
}
