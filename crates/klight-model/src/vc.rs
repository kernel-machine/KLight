//! Virtual console: a tree of widgets. Behaviours (solo frames, cue
//! advance, ...) are core rules, not UI logic.

use serde::{Deserialize, Serialize};

use crate::fixture_def::Rgb8;
use crate::function::TimeValue;
use crate::ids::{AreaId, FunctionId, WidgetId};
use crate::runtime::ActiveFunction;

/// Whether a widget is lit, on screen and on controller LEDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WidgetLight {
    #[default]
    Off,
    On,
    /// What lights the widget is paused.
    Paused,
}

/// Light of a widget bound to `function`. A blackout button follows the
/// blackout. Other widgets are lit while their function runs; a button that
/// starts it ([`ButtonAction::Toggle`] or [`ButtonAction::Flash`]) is also lit
/// while a running chaser or collection plays it. The function's own state wins
/// over theirs, and a running one over a paused one.
pub fn widget_light(
    kind: &WidgetKind,
    function: Option<FunctionId>,
    blackout: bool,
    active: &[ActiveFunction],
) -> WidgetLight {
    if matches!(
        kind,
        WidgetKind::Button {
            action: ButtonAction::Blackout
        }
    ) {
        return if blackout {
            WidgetLight::On
        } else {
            WidgetLight::Off
        };
    }
    // A knob bound to an area comes here without a function (see
    // [`Widget::bound_function`]), so the area does not matter.
    let Some(f) = function.filter(|_| kind.uses_function(None)) else {
        return WidgetLight::Off;
    };
    let light = |paused| {
        if paused {
            WidgetLight::Paused
        } else {
            WidgetLight::On
        }
    };
    if let Some(own) = active.iter().find(|a| a.id == f) {
        return light(own.paused);
    }
    if !matches!(
        kind,
        WidgetKind::Button {
            action: ButtonAction::Toggle | ButtonAction::Flash
        }
    ) {
        return WidgetLight::Off;
    }
    // `false < true`: a running one wins over a paused one.
    active
        .iter()
        .filter(|a| a.playing.contains(&f))
        .map(|a| a.paused)
        .min()
        .map_or(WidgetLight::Off, light)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ButtonAction {
    /// Press starts, press again stops.
    #[default]
    Toggle,
    /// Active while held.
    Flash,
    Blackout,
    StopAll,
    TapTempo,
    /// Back to the whole area of the widget, gliding in its glide time.
    ResetFocus,
    /// To the focus the widget keeps, gliding in its glide time.
    RecallFocus,
}

/// A focus a button recalls: the center and zoom of the sub-rectangle of an
/// area (see [`crate::AreaFocus`]).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FocusPreset {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum SliderMode {
    /// Controls the level of the attached function.
    #[default]
    Playback,
    /// Scales the intensity of the attached function.
    Submaster,
    /// Controls the grand master.
    GrandMaster,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WidgetKind {
    Frame {
        pages: u16,
    },
    /// Only one child function active at a time.
    SoloFrame,
    Button {
        action: ButtonAction,
    },
    Slider {
        mode: SliderMode,
    },
    Knob,
    XyPad,
    SpeedDial,
    CueList,
    Animation,
    Label,
    Clock,
}

impl WidgetKind {
    /// Whether a widget of this kind, moving `area` or not, does something
    /// with a function. Only these can be bound to one.
    pub fn uses_function(&self, area: Option<AreaId>) -> bool {
        match self {
            WidgetKind::Button { action } => {
                matches!(action, ButtonAction::Toggle | ButtonAction::Flash)
            }
            WidgetKind::Slider { mode } => {
                matches!(mode, SliderMode::Playback | SliderMode::Submaster)
            }
            // A knob bound to an area sets its zoom instead.
            WidgetKind::Knob => area.is_none(),
            WidgetKind::CueList | WidgetKind::Animation => true,
            WidgetKind::Frame { .. }
            | WidgetKind::SoloFrame
            | WidgetKind::XyPad
            | WidgetKind::SpeedDial
            | WidgetKind::Label
            | WidgetKind::Clock => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct WidgetProps {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub label: String,
    pub color: Option<Rgb8>,
    /// Page of the parent frame the widget belongs to.
    #[serde(default)]
    pub page: u16,
    /// Area whose focus the widget moves: an XY pad moves its center, a knob
    /// sets its zoom, and the focus buttons act on it.
    #[serde(default)]
    pub area: Option<AreaId>,
    /// Time the focus takes to get there (0: at once).
    #[serde(default)]
    pub glide: TimeValue,
    /// The focus a [`ButtonAction::RecallFocus`] button goes to.
    #[serde(default)]
    pub focus: Option<FocusPreset>,
    /// Whether an XY pad shows its zoom fader next to the pad.
    #[serde(default = "default_true")]
    pub show_zoom: bool,
}

fn default_true() -> bool {
    true
}

impl Default for WidgetProps {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            label: String::new(),
            color: None,
            page: 0,
            area: None,
            glide: TimeValue::default(),
            focus: None,
            show_zoom: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Widget {
    pub id: WidgetId,
    pub kind: WidgetKind,
    pub props: WidgetProps,
    #[serde(default)]
    pub function: Option<FunctionId>,
    #[serde(default)]
    pub children: Vec<Widget>,
}

impl Widget {
    /// The function the widget acts on: `None` if it is bound to none or does
    /// not use one (shows saved by earlier versions can hold such leftovers).
    pub fn bound_function(&self) -> Option<FunctionId> {
        self.function
            .filter(|_| self.kind.uses_function(self.props.area))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct VirtualConsole {
    pub widgets: Vec<Widget>,
}

impl VirtualConsole {
    /// Depth-first search for a widget.
    pub fn find(&self, id: WidgetId) -> Option<&Widget> {
        fn walk(ws: &[Widget], id: WidgetId) -> Option<&Widget> {
            for w in ws {
                if w.id == id {
                    return Some(w);
                }
                if let Some(found) = walk(&w.children, id) {
                    return Some(found);
                }
            }
            None
        }
        walk(&self.widgets, id)
    }

    /// Parent of a widget (None for top-level widgets or unknown ids).
    pub fn parent_of(&self, id: WidgetId) -> Option<&Widget> {
        fn walk(ws: &[Widget], id: WidgetId) -> Option<&Widget> {
            for w in ws {
                if w.children.iter().any(|c| c.id == id) {
                    return Some(w);
                }
                if let Some(found) = walk(&w.children, id) {
                    return Some(found);
                }
            }
            None
        }
        walk(&self.widgets, id)
    }

    /// Unbinds the widgets that do not use the function they are bound to.
    pub fn drop_unused_functions(&mut self) {
        fn walk(ws: &mut [Widget]) {
            for w in ws {
                w.function = w.bound_function();
                walk(&mut w.children);
            }
        }
        walk(&mut self.widgets);
    }

    pub fn for_each<'a>(&'a self, f: &mut impl FnMut(&'a Widget)) {
        fn walk<'a>(ws: &'a [Widget], f: &mut impl FnMut(&'a Widget)) {
            for w in ws {
                f(w);
                walk(&w.children, f);
            }
        }
        walk(&self.widgets, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: FunctionId = FunctionId(1);
    const CHASER: FunctionId = FunctionId(10);

    fn button(action: ButtonAction) -> WidgetKind {
        WidgetKind::Button { action }
    }

    fn running(id: FunctionId, step_function: Option<FunctionId>, paused: bool) -> ActiveFunction {
        ActiveFunction {
            id,
            level: 1.0,
            position: None,
            paused,
            playing: step_function.into_iter().collect(),
        }
    }

    fn light(kind: WidgetKind, active: &[ActiveFunction]) -> WidgetLight {
        widget_light(&kind, Some(SCENE), false, active)
    }

    #[test]
    fn buttons_light_while_a_chaser_plays_their_function() {
        let playing = [running(CHASER, Some(SCENE), false)];
        for action in [ButtonAction::Toggle, ButtonAction::Flash] {
            assert_eq!(light(button(action), &playing), WidgetLight::On);
        }
        let other = [running(CHASER, Some(FunctionId(2)), false)];
        assert_eq!(
            light(button(ButtonAction::Toggle), &other),
            WidgetLight::Off
        );
        assert_eq!(light(button(ButtonAction::Toggle), &[]), WidgetLight::Off);
    }

    #[test]
    fn only_start_buttons_follow_chaser_steps() {
        let playing = [running(CHASER, Some(SCENE), false)];
        for kind in [
            WidgetKind::Slider {
                mode: SliderMode::Playback,
            },
            WidgetKind::Knob,
            button(ButtonAction::StopAll),
        ] {
            assert_eq!(light(kind, &playing), WidgetLight::Off);
        }
    }

    #[test]
    fn own_state_wins_over_chasers_and_running_over_paused() {
        let toggle = || button(ButtonAction::Toggle);
        let paused = running(CHASER, Some(SCENE), true);
        let other = running(FunctionId(11), Some(SCENE), false);
        assert_eq!(
            light(toggle(), std::slice::from_ref(&paused)),
            WidgetLight::Paused
        );
        assert_eq!(light(toggle(), &[paused.clone(), other]), WidgetLight::On);
        let own = running(SCENE, None, false);
        assert_eq!(light(toggle(), &[paused, own]), WidgetLight::On);
    }

    #[test]
    fn a_function_left_on_a_widget_that_does_not_use_one_never_lights_it() {
        let own = [running(SCENE, None, false)];
        for kind in [
            button(ButtonAction::StopAll),
            button(ButtonAction::TapTempo),
            button(ButtonAction::ResetFocus),
            button(ButtonAction::RecallFocus),
            WidgetKind::Slider {
                mode: SliderMode::GrandMaster,
            },
        ] {
            assert_eq!(light(kind.clone(), &own), WidgetLight::Off, "{kind:?}");
        }
    }

    #[test]
    fn blackout_buttons_follow_the_blackout_only() {
        let kind = button(ButtonAction::Blackout);
        let own = [running(SCENE, None, false)];
        assert_eq!(
            widget_light(&kind, Some(SCENE), false, &own),
            WidgetLight::Off
        );
        assert_eq!(widget_light(&kind, None, true, &[]), WidgetLight::On);
    }
}
