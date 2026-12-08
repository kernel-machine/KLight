//! Global input mappings (MIDI/OS2L → actions), stored in the show.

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
    /// A key of the computer keyboard (SPEC §10.4), with the modifiers held.
    /// `code` is the physical key (`KeyboardEvent.code`, e.g. `KeyA`,
    /// `Digit1`, `F6`, `ArrowUp`), so a binding does not depend on the layout.
    Key {
        code: String,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        shift: bool,
        #[serde(default)]
        alt: bool,
    },
}

/// The device name of every keyboard binding: clients forward their key
/// events under it, and mappings of keys carry it.
pub const KEYBOARD_DEVICE: &str = "keyboard";

/// Whether a key code is a modifier on its own (Shift, Control, Alt, Meta...):
/// it is never a binding, only part of one.
pub fn is_modifier_key(code: &str) -> bool {
    ["Shift", "Control", "Alt", "Meta", "OS", "AltGraph"]
        .iter()
        .any(|m| code.starts_with(m))
}

impl InputMessage {
    /// Why this message cannot be a mapping, if it cannot. Only keys can be
    /// refused: see [`key_refusal`].
    pub fn refusal(&self) -> Option<String> {
        match self {
            InputMessage::Key {
                code, ctrl, alt, ..
            } => key_refusal(code, *ctrl, *alt),
            _ => None,
        }
    }
}

/// Why a key cannot be bound, if it cannot: the keys the browser or the
/// system keeps for itself, and codes that do not name one key. Shift does
/// not matter.
pub fn key_refusal(code: &str, ctrl: bool, alt: bool) -> Option<String> {
    let known =
        !code.is_empty() && code.len() <= 24 && code.chars().all(|c| c.is_ascii_alphanumeric());
    if !known {
        // A made-up code may be long: do not repeat it whole.
        let shown: String = code.chars().take(24).collect();
        return Some(format!("{shown:?} is not a key"));
    }
    let modifier = is_modifier_key(code);
    let letter_or_digit = (code.starts_with("Key") && code.len() == 4)
        || (code.starts_with("Digit") && code.len() == 6);
    let reserved = modifier
        || matches!(
            code,
            "Escape" | "Tab" | "F1" | "F5" | "F11" | "F12" | "ContextMenu" | "PrintScreen"
        )
        || (ctrl && (letter_or_digit || matches!(code, "F4" | "Tab")))
        || (alt && matches!(code, "F4" | "Tab" | "ArrowLeft" | "ArrowRight"));
    reserved.then(|| format!("{code} is kept by the browser or the system"))
}

/// A control of a cue list widget, which steps through a cue list or a chaser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum StepControl {
    Previous,
    Next,
    Pause,
    Stop,
}

impl StepControl {
    pub const ALL: [StepControl; 4] = [
        StepControl::Previous,
        StepControl::Next,
        StepControl::Pause,
        StepControl::Stop,
    ];

    pub fn label(self) -> &'static str {
        match self {
            StepControl::Previous => "Previous",
            StepControl::Next => "Next",
            StepControl::Pause => "Pause",
            StepControl::Stop => "Stop",
        }
    }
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
    /// Previous, Next or Stop of a cue list widget (the widget itself mapped
    /// with `Widget` keeps meaning Next).
    StepList {
        widget: WidgetId,
        control: StepControl,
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
            | InputTarget::Animation { widget: id, .. }
            | InputTarget::StepList { widget: id, .. } => Some(*id),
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
    /// Device name (MIDI port or OS2L input name). Devices
    /// are matched by name so they are recognised after hot-plug.
    pub device: String,
    pub message: InputMessage,
    pub target: InputTarget,
}

impl InputMapping {
    /// Whether a message from a device is the control of this mapping.
    pub fn matches(&self, device: &str, message: &InputMessage) -> bool {
        self.device == device && self.message == *message
    }
}

/// Whether a key is bound to something (SPEC §10.4): a client forwards it
/// only then.
pub fn key_is_bound(mappings: &[InputMapping], key: &InputMessage) -> bool {
    mappings.iter().any(|m| m.matches(KEYBOARD_DEVICE, key))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputDeviceKind {
    Midi,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: &str, ctrl: bool, alt: bool) -> InputMessage {
        InputMessage::Key {
            code: code.into(),
            ctrl,
            shift: false,
            alt,
        }
    }

    #[test]
    fn ordinary_keys_are_accepted() {
        for m in [
            key("KeyA", false, false),
            key("Digit1", false, false),
            key("F6", false, false),
            key("ArrowUp", true, false),
            key("Space", false, false),
            key("KeyG", false, true),
        ] {
            assert_eq!(m.refusal(), None, "{m:?}");
        }
    }

    #[test]
    fn keys_the_browser_or_system_keeps_are_refused() {
        for m in [
            key("ControlLeft", false, false),
            key("ShiftRight", false, false),
            key("MetaLeft", false, false),
            key("Escape", false, false),
            key("Tab", false, false),
            key("F5", false, false),
            key("F11", false, false),
            key("KeyW", true, false),
            key("Digit3", true, false),
            key("F4", false, true),
            key("ArrowLeft", false, true),
            key("", false, false),
            key("Key A", false, false),
        ] {
            assert!(m.refusal().is_some(), "{m:?}");
        }
    }

    #[test]
    fn a_key_is_bound_with_its_modifiers_on_the_keyboard_only() {
        let mapping = |device: &str| InputMapping {
            id: MappingId(1),
            device: device.into(),
            message: InputMessage::Key {
                code: "KeyG".into(),
                ctrl: false,
                shift: true,
                alt: false,
            },
            target: InputTarget::Blackout,
        };
        let shift_g = InputMessage::Key {
            code: "KeyG".into(),
            ctrl: false,
            shift: true,
            alt: false,
        };
        assert!(key_is_bound(&[mapping(KEYBOARD_DEVICE)], &shift_g));
        assert!(!key_is_bound(&[mapping("APC mini")], &shift_g));
        assert!(!key_is_bound(
            &[mapping(KEYBOARD_DEVICE)],
            &key("KeyG", false, false)
        ));
    }

    #[test]
    fn other_messages_are_never_refused() {
        assert_eq!(
            InputMessage::MidiNote {
                channel: 0,
                note: 1
            }
            .refusal(),
            None
        );
    }
}
