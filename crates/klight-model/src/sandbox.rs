//! The sandbox command log (SPEC §8.5).

use serde::{Deserialize, Serialize};

use crate::command::Command;

/// The edits made in a sandbox, in order: what the commit replays on the live
/// show and what is saved to reopen the sandbox after a restart.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct SandboxLog {
    pub commands: Vec<Command>,
}
