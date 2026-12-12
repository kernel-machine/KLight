//! What the buttons and commands of DJ software (OS2L) do (SPEC §10.3).
//!
//! They are not keys of a controller. VirtualDJ turns a button into a switch
//! once it is told its light: a press sends the opposite state and a release
//! nothing, or with `while_pressed` the opposite of the press. It applies the
//! light late, so a pad pressed fast may send the state it already has: what a
//! button says is not to be trusted, only that it said something. A button it was
//! told nothing about sends `on` when pressed and `off` when released. A
//! command is sent at the press only. So every message of a switch is a press,
//! as is the `on` of any other button, except on what is held (flash); a command
//! presses when its value rises or repeats; and neither has anything to catch.

use std::collections::{BTreeMap, BTreeSet};

use klight_model::input_map::{InputMessage, InputTarget};
use klight_model::vc::{speed_from_fader, WidgetKind};
use klight_model::{AnimationControl, Command, RuntimeSnapshot, Show, WidgetId};

use crate::mapping::{animated, target_is_live};

/// The control of a device.
type Control = (String, InputMessage);

/// Whether a target is held: it needs to know when it is let go.
pub(crate) fn is_momentary(show: &Show, target: &InputTarget) -> bool {
    let InputTarget::Widget { id } = target else {
        return false;
    };
    show.virtual_console
        .find(*id)
        .is_some_and(|w| matches!(w.kind, WidgetKind::Button { action } if action.is_momentary()))
}

/// Whether a command sets a value on a target; a button presses everything
/// that is not one. A speed dial takes a tempo from a command, a tap from a
/// button.
fn is_level(show: &Show, target: &InputTarget, button: bool) -> bool {
    match target {
        InputTarget::GrandMaster => true,
        InputTarget::Animation { control, .. } => control.is_level(),
        InputTarget::Widget { id } => show.virtual_console.find(*id).is_none_or(|w| match w.kind {
            WidgetKind::Button { .. } | WidgetKind::CueList => false,
            WidgetKind::SpeedDial => !button,
            _ => true,
        }),
        _ => false,
    }
}

#[derive(Debug, Default)]
pub(crate) struct DjControls {
    /// The momentary widgets each control holds.
    held: BTreeMap<Control, BTreeSet<WidgetId>>,
    /// The last value of each command, to tell a press.
    values: BTreeMap<Control, f32>,
    /// The buttons that were told a light: switches in the software.
    switches: BTreeSet<Control>,
}

impl DjControls {
    pub(crate) fn reset_device(&mut self, device: &str) {
        self.held.retain(|(d, _), _| d != device);
        self.values.retain(|(d, _), _| d != device);
    }

    /// A button was told its light.
    pub(crate) fn light_told(&mut self, device: &str, message: InputMessage) {
        self.switches.insert((device.to_owned(), message));
    }

    pub(crate) fn is_switch(&self, device: &str, message: &InputMessage) -> bool {
        self.switches
            .contains(&(device.to_owned(), message.clone()))
    }

    /// No software is left on a device: the next one to come may have been
    /// restarted, with no switches.
    pub(crate) fn forget_lights(&mut self, device: &str) {
        self.switches.retain(|(d, _)| d != device);
    }

    /// Every connection was lost without a word: lets go of all that is held,
    /// device by device.
    pub(crate) fn all_gone(&mut self, show: &Show) -> Vec<(String, Vec<Command>)> {
        let held: Vec<Control> = self.held.keys().cloned().collect();
        let released = held
            .into_iter()
            .map(|control| {
                let commands = self.release(show, &control);
                (control.0, commands)
            })
            .collect();
        self.values.clear();
        self.switches.clear();
        released
    }

    /// The software of a control is gone: lets go of what the control holds.
    pub(crate) fn gone(
        &mut self,
        show: &Show,
        device: &str,
        message: &InputMessage,
    ) -> Vec<Command> {
        let control = (device.to_owned(), message.clone());
        self.values.remove(&control);
        self.release(show, &control)
    }

    fn release(&mut self, show: &Show, control: &Control) -> Vec<Command> {
        let held = self.held.remove(control).unwrap_or_default();
        held.into_iter()
            // A widget that is gone (another show was loaded) has nothing to
            // release.
            .filter(|id| show.virtual_console.find(*id).is_some())
            .map(|id| Command::WidgetRelease { id })
            .collect()
    }

    /// A button (`value` 1 for on, 0 for off) or a command with its value.
    pub(crate) fn translate(
        &mut self,
        show: &Show,
        rt: &RuntimeSnapshot,
        visible: &BTreeSet<WidgetId>,
        device: &str,
        message: &InputMessage,
        value: f32,
    ) -> Vec<Command> {
        let control = (device.to_owned(), message.clone());
        let button = matches!(message, InputMessage::Os2lButton { .. });
        let on = value >= 0.5;
        // Every message of a switch comes from a press; another button says
        // `off` when it is let go. A command is pressed when it rises to half
        // or more, or says the same again: no release comes in between.
        let pressed = if button {
            on || self.switches.contains(&control)
        } else {
            let last = self.values.insert(control.clone(), value);
            on && last.is_none_or(|last| last < 0.5 || last == value)
        };
        let held_before = self.held.get(&control).cloned().unwrap_or_default();
        // A button lets go with `off`. A command sends no release: its next
        // press ends what it holds, also on a page that is not showing.
        let lets_go = !on || (!button && pressed);
        let mut out = if lets_go {
            self.release(show, &control)
        } else {
            Vec::new()
        };
        let mappings = show.input_mappings.iter().filter(|m| {
            m.device == device && m.message == *message && target_is_live(&m.target, visible)
        });
        for m in mappings {
            if is_level(show, &m.target, button) {
                if !button {
                    out.extend(set_level(show, rt, &m.target, value));
                }
            } else if is_momentary(show, &m.target) {
                let InputTarget::Widget { id } = m.target else {
                    continue;
                };
                if button {
                    if on && self.held.entry(control.clone()).or_default().insert(id) {
                        out.push(Command::WidgetPress { id });
                    }
                } else if pressed
                    && !held_before.contains(&id)
                    && self.held.entry(control.clone()).or_default().insert(id)
                {
                    out.push(Command::WidgetPress { id });
                }
            } else if pressed {
                if let InputTarget::Animation {
                    widget,
                    control: AnimationControl::Reset,
                } = m.target
                {
                    // Back to the saved movement for every pattern of the widget.
                    if let Some((f, _)) = animated(show, rt, widget) {
                        out.extend(crate::mapping::reset_patterns(show, widget, f));
                    }
                } else {
                    out.extend(press(show, rt, &m.target));
                }
            }
        }
        out
    }
}

/// The command of a press. What switches is switched by the engine: the state
/// this side knows may be a message behind.
fn press(show: &Show, rt: &RuntimeSnapshot, target: &InputTarget) -> Option<Command> {
    Some(match target {
        InputTarget::Widget { id } => Command::WidgetPress { id: *id },
        InputTarget::Blackout => Command::ToggleBlackout,
        InputTarget::TapTempo => Command::TapTempo,
        InputTarget::ResumeSync => Command::ResumeSync,
        InputTarget::FramePageNext { frame } => Command::FramePageNext { frame: *frame },
        InputTarget::FramePagePrevious { frame } => Command::FramePagePrevious { frame: *frame },
        InputTarget::FaderRelease { fader } => {
            let holds = show
                .virtual_console
                .find(*fader)
                .is_some_and(|w| w.holds_channels());
            return holds.then_some(Command::ReleaseWidgetChannels { widget: *fader });
        }
        InputTarget::StepList { widget, control } => {
            return crate::mapping::step_command(show, *widget, *control)
        }
        InputTarget::Animation { widget, control } => {
            let (f, kind) = animated(show, rt, *widget)?;
            if !control.applies_to(kind) {
                return None;
            }
            match control {
                AnimationControl::Reset => Command::ResetEffectOverrides { id: f },
                _ => Command::ToggleFunction { id: f },
            }
        }
        InputTarget::GrandMaster => return None,
    })
}

/// A command on a level: set as it is.
fn set_level(
    show: &Show,
    rt: &RuntimeSnapshot,
    target: &InputTarget,
    value: f32,
) -> Option<Command> {
    Some(match target {
        InputTarget::GrandMaster => Command::SetGrandMaster { level: value },
        InputTarget::Widget { id } => match show.virtual_console.find(*id)?.kind {
            WidgetKind::Slider { .. } | WidgetKind::Knob => {
                Command::WidgetSetValue { id: *id, value }
            }
            // 0..=100 % is 40..240 BPM, as a MIDI control.
            WidgetKind::SpeedDial => Command::WidgetSetValue {
                id: *id,
                value: 40.0 + value * 200.0,
            },
            _ => return None,
        },
        InputTarget::Animation { widget, control } => {
            let (f, kind) = animated(show, rt, *widget)?;
            if !control.applies_to(kind) {
                return None;
            }
            match control.override_at(value) {
                Some(value) => Command::SetEffectOverride { id: f, value },
                // Only a running function has a speed.
                None if rt.state.active.iter().any(|a| a.id == f) => Command::SetFunctionSpeed {
                    id: f,
                    speed: speed_from_fader(value),
                },
                None => return None,
            }
        }
        _ => return None,
    })
}
