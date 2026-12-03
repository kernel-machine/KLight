//! The sandbox command log (SPEC §8.5).

use serde::{Deserialize, Serialize};

use crate::command::Command;
use crate::ids::{FunctionId, WidgetId};

/// The edits made in a sandbox, in order: what the commit replays on the live
/// show and what is saved to reopen the sandbox after a restart.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct SandboxLog {
    pub commands: Vec<Command>,
}

/// Something the sandbox user has *detached* from the live (SPEC §8.5): the
/// commands of the live that act on it no longer reach it in the sandbox,
/// until it is told to follow the live again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SandboxItem {
    Function {
        id: FunctionId,
    },
    /// A channel fader of the console.
    Fader {
        widget: WidgetId,
    },
    /// A palette button of the console.
    Palette {
        widget: WidgetId,
    },
}
