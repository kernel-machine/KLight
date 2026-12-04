//! User fixture definitions on disk (SPEC §7.3): the JSON of a
//! `FixtureDefinition` with a `format_version` field.

use klight_model::FixtureDefinition;
use serde::{Deserialize, Serialize};

use crate::check::{check_definition, has_errors};
use klight_model::DefinitionIssue;

/// Version written in user definition files.
pub const USER_FORMAT_VERSION: u32 = 1;

/// Largest user definition file accepted.
pub const MAX_USER_FILE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum UserFileError {
    #[error("file too large")]
    TooLarge,
    #[error("not a fixture definition: {0}")]
    Malformed(String),
    #[error(
        "format version {found} is not supported (this build reads up to {USER_FORMAT_VERSION})"
    )]
    Version { found: u32 },
    #[error("the definition has errors: {}", .0.iter().filter(|i| i.severity == klight_model::IssueSeverity::Error).map(|i| format!("{}: {}", i.field, i.message)).collect::<Vec<_>>().join("; "))]
    Invalid(Vec<DefinitionIssue>),
}

#[derive(Serialize)]
struct FileOut<'a> {
    format_version: u32,
    #[serde(flatten)]
    definition: &'a FixtureDefinition,
}

#[derive(Deserialize)]
struct FileIn {
    format_version: u32,
    #[serde(flatten)]
    definition: FixtureDefinition,
}

/// Serializes a definition as a user file.
pub fn definition_to_json(def: &FixtureDefinition) -> String {
    serde_json::to_string_pretty(&FileOut {
        format_version: USER_FORMAT_VERSION,
        definition: def,
    })
    .unwrap_or_default()
}

/// Reads a user file and checks it: a file with errors is rejected whole.
/// Returns the definition with the warnings found.
pub fn definition_from_json(
    text: &str,
) -> Result<(FixtureDefinition, Vec<DefinitionIssue>), UserFileError> {
    if text.len() > MAX_USER_FILE_BYTES {
        return Err(UserFileError::TooLarge);
    }
    let file: FileIn =
        serde_json::from_str(text).map_err(|e| UserFileError::Malformed(e.to_string()))?;
    if file.format_version == 0 || file.format_version > USER_FORMAT_VERSION {
        return Err(UserFileError::Version {
            found: file.format_version,
        });
    }
    let issues = check_definition(&file.definition);
    if has_errors(&issues) {
        return Err(UserFileError::Invalid(issues));
    }
    Ok((file.definition, issues))
}

/// The id of a user definition: 1 to 64 characters of `a-z`, `0-9` and `-`,
/// derived from manufacturer and model. `None` when nothing usable is left.
pub fn user_definition_id(manufacturer: &str, model: &str) -> Option<String> {
    let mut id = String::new();
    let mut pending_dash = false;
    for c in manufacturer.chars().chain([' ']).chain(model.chars()) {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if pending_dash && !id.is_empty() {
                id.push('-');
            }
            pending_dash = false;
            id.push(c);
        } else {
            pending_dash = true;
        }
    }
    id.truncate(64);
    while id.ends_with('-') {
        id.pop();
    }
    (!id.is_empty()).then_some(id)
}

/// Whether `id` has the shape of a user definition id (never a path).
pub fn is_valid_user_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
