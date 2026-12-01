//! Global input mappings (MIDI/OSC/OS2L → actions), stored in the show.

use serde::{Deserialize, Serialize};

use crate::ids::{MappingId, WidgetId};

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputMessage {
    /// MIDI channel is 0-based (0..=15).
    MidiNote {
        channel: u8,
        note: u8,
    },
    MidiCc {
        channel: u8,
        controller: u8,
    },
    Osc {
        path: String,
    },
    /// An OS2L button (VirtualDJ `os2l_button`): its name and, if the
    /// software sends one, its page, both as received.
    Os2lButton {
        name: String,
        #[serde(default)]
        page: String,
    },
    /// An OS2L command (VirtualDJ `os2l_cmd`), by its number. It carries a
    /// value, which is set as it is (SPEC §10.3).
    Os2lCmd {
        id: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputTarget {
    Widget {
        id: WidgetId,
    },
    GrandMaster,
    Blackout,
    TapTempo,
    /// Gives the tempo back to the suspended source.
    ResumeSync,
    /// Page of a frame forward / back (a mapping to a frame that is not
    /// visible is ignored, like one to any widget).
    FramePageNext {
        frame: WidgetId,
    },
    FramePagePrevious {
        frame: WidgetId,
    },
    /// The release button under a channel fader.
    FaderRelease {
        fader: WidgetId,
    },
    /// A control of an animation widget.
    Animation {
        widget: WidgetId,
        control: crate::overrides::AnimationControl,
    },
}

impl InputTarget {
    /// The widget the target sits on; `None` for the global ones.
    pub fn widget(&self) -> Option<WidgetId> {
        match self {
            InputTarget::Widget { id }
            | InputTarget::FramePageNext { frame: id }
            | InputTarget::FramePagePrevious { frame: id }
            | InputTarget::FaderRelease { fader: id }
            | InputTarget::Animation { widget: id, .. } => Some(*id),
            InputTarget::GrandMaster
            | InputTarget::Blackout
            | InputTarget::TapTempo
            | InputTarget::ResumeSync => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct InputMapping {
    pub id: MappingId,
    /// Device name (MIDI port name, OSC listener or OS2L input name). Devices
    /// are matched by name so they are recognised after hot-plug.
    pub device: String,
    pub message: InputMessage,
    pub target: InputTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputDeviceKind {
    Midi,
    Osc {
        port: u16,
    },
    /// An OS2L server on a TCP port, advertised on the network (SPEC §10.3).
    Os2l {
        port: u16,
    },
}

/// What a controller LED does in one widget state, chosen by the user among
/// the behaviours of the controller profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LedBehavior {
    /// LED off.
    Off,
    /// Profile behaviour identified by its MIDI feedback channel (0-based),
    /// e.g. "On 100% brightness" or "Pulsing 1/4" on the Akai APC mini mk2.
    Channel { channel: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct InputDeviceConfig {
    pub name: String,
    pub kind: InputDeviceKind,
    /// Controller profile for feedback: file stem in `profiles/controllers` (TOML)
    /// or `profiles/qlcplus` (QLC+ `.qxi`).
    #[serde(default)]
    pub profile: Option<String>,
    /// LED while the widget is on (its function runs); `None` = profile default.
    #[serde(default)]
    pub feedback_active: Option<LedBehavior>,
    /// LED while the widget is off; `None` = off.
    #[serde(default)]
    pub feedback_inactive: Option<LedBehavior>,
}
