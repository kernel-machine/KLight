//! Virtual console: a tree of widgets. Behaviours (solo frames, cue
//! advance, ...) are core rules, not UI logic.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::fixture_def::Attribute;
use crate::fixture_def::Rgb8;
use crate::function::TimeValue;
use crate::ids::{AreaId, FixtureId, FunctionId, GroupId, PaletteId, UniverseId, WidgetId};
use crate::input_map::InputTarget;
use crate::runtime::{ActiveFunction, SyncState, TempoStatus};

/// Whether a widget is lit, on screen and on controller LEDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WidgetLight {
    #[default]
    Off,
    On,
    /// What lights the widget is paused.
    Paused,
}

/// Light of a resume sync button or key: lit while the chosen source drives
/// the clock, blinking like a paused one while it is suspended.
pub fn sync_light(tempo: &TempoStatus) -> WidgetLight {
    match tempo.sync_state() {
        SyncState::Following => WidgetLight::On,
        SyncState::Suspended => WidgetLight::Paused,
        SyncState::Off | SyncState::Waiting | SyncState::Lost => WidgetLight::Off,
    }
}

/// Light of a widget. A blackout button follows the blackout, a pause button
/// is lit while its function is paused, and a restart button is never lit. Other widgets are
/// lit while their [function](Widget::bound_function) runs; a button that
/// starts it ([`ButtonAction::Toggle`] or [`ButtonAction::Flash`]) is also lit
/// while a running chaser or collection plays it. The function's own state wins
/// over theirs, and a running one over a paused one. A palette button is lit
/// while it is applied (listed in `palettes`), and a resume sync button as
/// [`sync_light`] says.
pub fn widget_light(
    widget: &Widget,
    blackout: bool,
    active: &[ActiveFunction],
    palettes: &[WidgetId],
    tempo: &TempoStatus,
) -> WidgetLight {
    let on = |lit: bool| {
        if lit {
            WidgetLight::On
        } else {
            WidgetLight::Off
        }
    };
    match widget.kind {
        WidgetKind::Button {
            action: ButtonAction::Blackout,
        } => return on(blackout),
        WidgetKind::Button {
            action: ButtonAction::ResumeSync,
        } => return sync_light(tempo),
        WidgetKind::Button { action } if action.is_palette() => {
            return on(palettes.contains(&widget.id));
        }
        _ => {}
    }
    let Some(f) = widget.bound_function() else {
        return WidgetLight::Off;
    };
    match widget.kind {
        // Momentary: they act, they do not show a state.
        WidgetKind::Button {
            action: ButtonAction::Restart,
        } => return WidgetLight::Off,
        // Lit while the function runs at its factor.
        WidgetKind::Button {
            action: ButtonAction::Speed,
        } => {
            return on(active
                .iter()
                .any(|a| a.id == f && (a.speed - widget.props.speed).abs() < 1e-3));
        }
        // Lit only while the function is paused.
        WidgetKind::Button {
            action: ButtonAction::Pause,
        } => {
            return if active.iter().any(|a| a.id == f && a.paused) {
                WidgetLight::Paused
            } else {
                WidgetLight::Off
            };
        }
        _ => {}
    }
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
        widget.kind,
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
    /// Gives the tempo back to the suspended source (SPEC §8.4).
    ResumeSync,
    /// Back to the whole area of the widget, gliding in its glide time.
    ResetFocus,
    /// To the focus the widget keeps, gliding in its glide time.
    RecallFocus,
    /// Releases the channel faders of the frame the button is in.
    ReleaseBank,
    /// Releases every channel fader of the console.
    ReleaseAll,
    /// Starts the function from the beginning (a running one is stopped and
    /// started again, with the same level).
    Restart,
    /// Pauses the running function where it is, or resumes it.
    Pause,
    /// Applies the widget's palette to its group, press again removes it
    /// (the live palettes layer).
    Palette,
    /// Applies the widget's palette to its group while held.
    PaletteFlash,
    /// Sets the speed of the running function to the widget's `speed`.
    Speed,
}

impl ButtonAction {
    /// Whether the button acts while held: its release ends what it does.
    pub fn is_momentary(self) -> bool {
        matches!(self, ButtonAction::Flash | ButtonAction::PaletteFlash)
    }

    /// Whether the button applies a palette.
    pub fn is_palette(self) -> bool {
        matches!(self, ButtonAction::Palette | ButtonAction::PaletteFlash)
    }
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
    /// Sets DMX channels directly, over everything (the raw channel layer of
    /// the Simple Desk).
    Channel,
    /// Sets the speed of the attached function: ¼ to 4 on a log scale, 1 in
    /// the middle ([`speed_from_fader`]).
    Speed,
}

/// The speeds a function can run at (SPEC §7.6, *Function speed*).
pub const SPEED_MIN: f32 = 1.0 / 16.0;
pub const SPEED_MAX: f32 = 16.0;

/// The speed a fader at `value` (0..1) sets: ¼ at 0, 1 at ½, 4 at 1.
pub fn speed_from_fader(value: f32) -> f32 {
    let v = if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.5
    };
    (4.0 * v - 2.0).exp2()
}

/// Where a fader sits for `speed` (the inverse of [`speed_from_fader`]).
pub fn fader_from_speed(speed: f32) -> f32 {
    if !speed.is_finite() || speed <= 0.0 {
        return 0.5;
    }
    ((speed.log2() + 2.0) / 4.0).clamp(0.0, 1.0)
}

/// What a slider in [`SliderMode::Channel`] drives. The core turns it into
/// DMX addresses when the show compiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChannelBinding {
    /// A channel of one fixture, by its place (0-based) in the mode: it
    /// follows a fixture that is re-addressed. The coarse channel of a 16-bit
    /// pair drives both bytes.
    FixtureChannel { fixture: FixtureId, channel: u16 },
    /// The same channel on every member of a group, named by its attribute.
    GroupChannel {
        group: GroupId,
        attribute: Attribute,
        /// Which one (0-based, in mode order) when a head has several
        /// channels with the attribute.
        #[serde(default)]
        index: u16,
    },
    /// One DMX byte (1-based address).
    Raw { universe: UniverseId, address: u16 },
}

/// Most faders a bank can be created with.
pub const MAX_BANK_FADERS: u16 = 64;

/// What the faders of a new bank are bound to: fader *i* takes the *i*-th.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FaderBankBinding {
    #[default]
    None,
    /// The channel of each member of a group that has it.
    Group {
        group: GroupId,
        attribute: Attribute,
        #[serde(default)]
        index: u16,
    },
    /// Consecutive channels of a fixture, from `first_channel` (0-based in the
    /// mode); a 16-bit pair counts once.
    Fixture {
        fixture: FixtureId,
        first_channel: u16,
    },
    /// Functions, for playback and submaster faders.
    Functions { functions: Vec<FunctionId> },
}

/// Most copies one `DuplicateWidgets` makes.
pub const MAX_DUPLICATES: u16 = 64;

/// How `ArrangeWidgets` lines widgets up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Arrangement {
    /// Left edges on the leftmost one.
    Left,
    /// Right edges on the rightmost one.
    Right,
    /// Top edges on the topmost one.
    Top,
    /// Bottom edges on the lowest one.
    Bottom,
    /// Centers on the vertical axis of the whole group.
    CenterHorizontal,
    /// Centers on the horizontal axis of the whole group.
    CenterVertical,
    /// Equal gaps between the widgets, the first and last staying put.
    DistributeHorizontal,
    DistributeVertical,
}

/// What a copy made by `DuplicateWidgets` is bound to, compared with the
/// widget it copies: copy *i* is *i* steps on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DuplicateStep {
    /// Bindings are copied as they are.
    #[default]
    None,
    /// The next function in the same folder, in FX tree order.
    NextFunction,
    /// Channel faders: the next channel of the same fixture (a 16-bit channel
    /// counts once); raw bindings: the next address.
    NextChannel,
    /// Channel faders on a fixture channel: the same channel on the next
    /// member of `group`.
    NextMember { group: GroupId },
}

fn one_page() -> u16 {
    1
}

/// Where a frame's pages stand: how many, and whether they wrap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageLayout {
    pub pages: u16,
    pub circular: bool,
}

impl WidgetKind {
    /// Pages of a frame or solo frame (`None` for other widgets).
    pub fn page_layout(&self) -> Option<PageLayout> {
        match self {
            WidgetKind::Frame {
                pages, circular, ..
            }
            | WidgetKind::SoloFrame {
                pages, circular, ..
            } => Some(PageLayout {
                pages: (*pages).max(1),
                circular: *circular,
            }),
            _ => None,
        }
    }
}

/// The page a step forward or back goes to, or `None` when the frame cannot
/// move that way (the end of a frame that is not circular, or a single page).
pub fn step_page(current: u16, layout: PageLayout, forward: bool) -> Option<u16> {
    let last = layout.pages.saturating_sub(1);
    if layout.pages <= 1 {
        return None;
    }
    match (forward, layout.circular) {
        (true, _) if current < last => Some(current + 1),
        (true, true) => Some(0),
        (false, _) if current > 0 && current <= last => Some(current - 1),
        (false, true) => Some(last),
        _ => None,
    }
}

/// The current page of a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FramePage {
    pub frame: WidgetId,
    pub page: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WidgetKind {
    Frame {
        #[serde(default = "one_page")]
        pages: u16,
        /// The last page goes on to the first and back.
        #[serde(default)]
        circular: bool,
        /// Optional names shown instead of "n/N"; missing ones are numbers.
        #[serde(default)]
        page_names: Vec<String>,
    },
    /// Only one child function active at a time.
    SoloFrame {
        #[serde(default = "one_page")]
        pages: u16,
        #[serde(default)]
        circular: bool,
        #[serde(default)]
        page_names: Vec<String>,
    },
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
    /// with a function. Only these are offered one.
    pub fn uses_function(&self, area: Option<AreaId>) -> bool {
        match self {
            WidgetKind::Button { action } => {
                matches!(
                    action,
                    ButtonAction::Toggle
                        | ButtonAction::Flash
                        | ButtonAction::Restart
                        | ButtonAction::Pause
                        | ButtonAction::Speed
                )
            }
            WidgetKind::Slider { mode } => {
                matches!(
                    mode,
                    SliderMode::Playback | SliderMode::Submaster | SliderMode::Speed
                )
            }
            // A knob bound to an area sets its zoom instead.
            WidgetKind::Knob => area.is_none(),
            WidgetKind::CueList | WidgetKind::Animation => true,
            WidgetKind::Frame { .. }
            | WidgetKind::SoloFrame { .. }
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
    /// What a slider in channel mode drives.
    #[serde(default)]
    pub channel: Option<ChannelBinding>,
    /// Time a channel fader takes to give its channels back (0: at once).
    #[serde(default)]
    pub release_fade: TimeValue,
    /// The palette a palette button applies.
    #[serde(default)]
    pub palette: Option<PaletteId>,
    /// The group a palette button applies it to, or whose pan and tilt an XY
    /// pad without an area sets.
    #[serde(default)]
    pub group: Option<GroupId>,
    /// Fade in and out of a palette button (0: at once).
    #[serde(default)]
    pub fade: TimeValue,
    /// Factor a `Speed` button sets (SPEC §7.6, *Function speed*).
    #[serde(default = "speed_one")]
    pub speed: f32,
    /// The movements an animation widget switches between besides the one it
    /// is bound to (SPEC §7.6, *Movement patterns and frame*).
    #[serde(default)]
    pub patterns: Vec<FunctionId>,
}

fn speed_one() -> f32 {
    1.0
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
            channel: None,
            release_fade: TimeValue::ZERO,
            palette: None,
            group: None,
            fade: TimeValue::ZERO,
            speed: 1.0,
            patterns: Vec::new(),
        }
    }
}

/// Most patterns an animation widget carries.
pub const MAX_PATTERNS: usize = 16;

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
    pub fn is_channel_fader(&self) -> bool {
        matches!(
            self.kind,
            WidgetKind::Slider {
                mode: SliderMode::Channel
            }
        )
    }

    /// An XY pad that sets the pan and tilt of a group: it names a group and no
    /// area (an area makes it a focus pad).
    pub fn is_position_pad(&self) -> bool {
        matches!(self.kind, WidgetKind::XyPad)
            && self.props.area.is_none()
            && self.props.group.is_some()
    }

    /// Whether the widget takes DMX channels on the raw layer when moved, and
    /// is released as a channel fader is.
    pub fn holds_channels(&self) -> bool {
        self.is_channel_fader() || self.is_position_pad()
    }

    /// The widget and everything inside it, depth first.
    pub fn for_each<'a>(&'a self, f: &mut impl FnMut(&'a Widget)) {
        f(self);
        self.children.iter().for_each(|c| c.for_each(f));
    }

    /// The patterns of an animation widget: the function it is bound to, then
    /// the others, each once and at most [`MAX_PATTERNS`]. Empty for any other
    /// widget.
    pub fn patterns(&self) -> Vec<FunctionId> {
        if !matches!(self.kind, WidgetKind::Animation) {
            return Vec::new();
        }
        let mut out: Vec<FunctionId> = Vec::new();
        for f in self.function.iter().chain(&self.props.patterns) {
            if !out.contains(f) && out.len() < MAX_PATTERNS {
                out.push(*f);
            }
        }
        out
    }

    /// The pattern the controls of an animation widget act on: the one in
    /// `selection` while it is still one of its patterns, else the function it
    /// is bound to.
    pub fn selected_pattern(
        &self,
        selection: &[crate::runtime::PatternSelection],
    ) -> Option<FunctionId> {
        let chosen = selection
            .iter()
            .find(|s| s.widget == self.id)
            .map(|s| s.function)
            .filter(|f| self.patterns().contains(f));
        chosen.or_else(|| self.bound_function())
    }

    /// The function the widget acts on: `None` if it is bound to none or does
    /// not use one. A widget keeps its `function` while its action, mode or
    /// area does not use it, so that changing back restores it: read this, not
    /// the field, to act on it.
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

    /// The `Speed` buttons whose factor is not one a function can run at: a
    /// press of one would only fail.
    pub fn bad_speed_buttons(&self) -> Vec<&Widget> {
        let mut out = Vec::new();
        self.for_each(&mut |w| {
            let speed_button = matches!(
                w.kind,
                WidgetKind::Button {
                    action: ButtonAction::Speed
                }
            );
            if speed_button && !(SPEED_MIN..=SPEED_MAX).contains(&w.props.speed) {
                out.push(w);
            }
        });
        out
    }

    /// The widgets that sit on a page their parent frame does not have (they
    /// would be lost). Empty when every widget is on a page its parent has.
    pub fn widgets_beyond_pages(&self) -> Vec<&Widget> {
        let mut out = Vec::new();
        self.for_each(&mut |w| {
            if let Some(layout) = w.kind.page_layout() {
                out.extend(w.children.iter().filter(|c| c.props.page >= layout.pages));
            }
        });
        out
    }

    /// Whether widget `id` is visible when each frame shows the page `pages`
    /// says. Does not allocate. Unknown ids are not visible.
    pub fn is_visible(&self, id: WidgetId, pages: &[FramePage]) -> bool {
        fn walk(ws: &[Widget], id: WidgetId, pages: &[FramePage]) -> Option<bool> {
            for w in ws {
                if w.id == id {
                    return Some(true);
                }
                let current = pages.iter().find(|p| p.frame == w.id).map_or(0, |p| p.page);
                let paged = w.kind.page_layout().is_some();
                for c in &w.children {
                    if paged && c.props.page != current {
                        // Hidden here; but the id may still be inside it.
                        if contains(std::slice::from_ref(c), id) {
                            return Some(false);
                        }
                        continue;
                    }
                    if let Some(v) = walk(std::slice::from_ref(c), id, pages) {
                        return Some(v);
                    }
                }
            }
            None
        }
        fn contains(ws: &[Widget], id: WidgetId) -> bool {
            ws.iter().any(|w| w.id == id || contains(&w.children, id))
        }
        walk(&self.widgets, id, pages).unwrap_or(false)
    }

    /// Whether widgets `a` and `b` can never be shown together: they sit on
    /// different pages of a frame that contains them both (or one of the
    /// pages holds the other). Unknown ids, a widget and itself and widgets
    /// outside any paged frame can be shown together.
    pub fn never_shown_together(&self, a: WidgetId, b: WidgetId) -> bool {
        /// The (frame, page) pairs from the top down to `id`, for paged frames.
        fn path(ws: &[Widget], id: WidgetId, out: &mut Vec<(WidgetId, u16)>) -> bool {
            for w in ws {
                if w.id == id {
                    return true;
                }
                let paged = w.kind.page_layout().is_some();
                for c in &w.children {
                    let before = out.len();
                    if paged {
                        out.push((w.id, c.props.page));
                    }
                    if path(std::slice::from_ref(c), id, out) {
                        return true;
                    }
                    out.truncate(before);
                }
            }
            false
        }
        let (mut pa, mut pb) = (Vec::new(), Vec::new());
        if !path(&self.widgets, a, &mut pa) || !path(&self.widgets, b, &mut pb) {
            return false;
        }
        pa.iter()
            .any(|(frame, page)| pb.iter().any(|(f, p)| f == frame && p != page))
    }

    /// What a mapping drives, in words, with where it is on the console:
    /// widgets with the same label are told apart by their frames and pages.
    pub fn describe_target(&self, target: &InputTarget) -> String {
        match target {
            InputTarget::Widget { id } => match self.find(*id) {
                Some(w) if w.props.label.is_empty() => {
                    format!("Widget {}{}", id.0, self.location(*id))
                }
                Some(w) => format!("Widget \"{}\"{}", w.props.label, self.location(*id)),
                None => format!("Widget {} (not on the console)", id.0),
            },
            InputTarget::FaderRelease { fader } => match self.find(*fader) {
                Some(w) if !w.props.label.is_empty() => format!(
                    "Release button of \"{}\"{}",
                    w.props.label,
                    self.location(*fader)
                ),
                Some(_) => format!(
                    "Release button of widget {}{}",
                    fader.0,
                    self.location(*fader)
                ),
                None => format!("Release button of widget {} (not on the console)", fader.0),
            },
            InputTarget::Animation { widget, control } => {
                let what = control.label();
                match self.find(*widget) {
                    Some(w) if !w.props.label.is_empty() => {
                        format!("{what} of \"{}\"{}", w.props.label, self.location(*widget))
                    }
                    Some(_) => format!("{what} of widget {}{}", widget.0, self.location(*widget)),
                    None => format!("{what} of widget {} (not on the console)", widget.0),
                }
            }
            InputTarget::StepList { widget, control } => {
                let what = control.label();
                match self.find(*widget) {
                    Some(w) if !w.props.label.is_empty() => {
                        format!("{what} of \"{}\"{}", w.props.label, self.location(*widget))
                    }
                    Some(_) => format!("{what} of widget {}{}", widget.0, self.location(*widget)),
                    None => format!("{what} of widget {} (not on the console)", widget.0),
                }
            }
            InputTarget::GrandMaster => "Grand master".into(),
            InputTarget::Blackout => "Blackout".into(),
            InputTarget::TapTempo => "Tap tempo".into(),
            InputTarget::ResumeSync => "Resume sync".into(),
            InputTarget::FramePageNext { frame } => {
                format!(
                    "Next page of {}{}",
                    self.frame_name(*frame),
                    self.location(*frame)
                )
            }
            InputTarget::FramePagePrevious { frame } => format!(
                "Previous page of {}{}",
                self.frame_name(*frame),
                self.location(*frame)
            ),
        }
    }

    /// A frame by its quoted label, or by its number without one.
    fn frame_name(&self, id: WidgetId) -> String {
        match self.find(id).map(|w| w.props.label.as_str()) {
            Some(label) if !label.is_empty() => format!("\"{label}\""),
            _ => format!("frame {}", id.0),
        }
    }

    /// ` (in "Inner", inside "Outer", page 2)`: the frames holding widget
    /// `id`, from the closest, with the page of each paged one. Empty for a
    /// widget outside frames.
    fn location(&self, id: WidgetId) -> String {
        let mut parts = Vec::new();
        let mut child = id;
        while let (Some(frame), Some(w)) = (self.parent_of(child), self.find(child)) {
            let mut part = self.frame_name(frame.id);
            if let WidgetKind::Frame {
                pages, page_names, ..
            }
            | WidgetKind::SoloFrame {
                pages, page_names, ..
            } = &frame.kind
            {
                if *pages > 1 {
                    let page = w.props.page;
                    match page_names.get(usize::from(page)).filter(|n| !n.is_empty()) {
                        Some(name) => part.push_str(&format!(", page \"{name}\"")),
                        None => part.push_str(&format!(", page {}", u32::from(page) + 1)),
                    }
                }
            }
            parts.push(part);
            child = frame.id;
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!(" (in {})", parts.join(", inside "))
        }
    }

    /// The widgets that are visible and active when each frame shows the page
    /// `pages` says (page 0 for frames not listed): those on the current page
    /// of every ancestor frame.
    pub fn visible(&self, pages: &[FramePage]) -> BTreeSet<WidgetId> {
        fn walk(ws: &[Widget], pages: &[FramePage], out: &mut BTreeSet<WidgetId>) {
            for w in ws {
                out.insert(w.id);
                let current = pages.iter().find(|p| p.frame == w.id).map_or(0, |p| p.page);
                if w.kind.page_layout().is_some() {
                    for c in &w.children {
                        if c.props.page == current {
                            walk(std::slice::from_ref(c), pages, out);
                        }
                    }
                } else {
                    walk(&w.children, pages, out);
                }
            }
        }
        let mut out = BTreeSet::new();
        walk(&self.widgets, pages, &mut out);
        out
    }

    /// The ids of all the widgets, at any depth.
    pub fn ids(&self) -> BTreeSet<WidgetId> {
        let mut out = BTreeSet::new();
        self.for_each(&mut |w| {
            out.insert(w.id);
        });
        out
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
            speed: 1.0,
            playing: step_function.into_iter().collect(),
            shuffle: None,
            pending: false,
        }
    }

    /// A widget bound to [`SCENE`].
    fn widget(kind: WidgetKind) -> Widget {
        Widget {
            id: WidgetId(1),
            kind,
            props: WidgetProps::default(),
            function: Some(SCENE),
            children: vec![],
        }
    }

    fn light(kind: WidgetKind, active: &[ActiveFunction]) -> WidgetLight {
        widget_light(&widget(kind), false, active, &[], &TempoStatus::default())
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
        let mut zoom_knob = widget(WidgetKind::Knob);
        zoom_knob.props.area = Some(AreaId(1));
        assert_eq!(
            widget_light(&zoom_knob, false, &own, &[], &TempoStatus::default()),
            WidgetLight::Off
        );
    }

    #[test]
    fn only_widgets_that_act_on_a_function_use_one() {
        let button = |action| (button(action), None);
        let slider = |mode| (WidgetKind::Slider { mode }, None);
        let frame = WidgetKind::Frame {
            pages: 1,
            circular: false,
            page_names: vec![],
        };
        let solo = WidgetKind::SoloFrame {
            pages: 1,
            circular: false,
            page_names: vec![],
        };
        let using = [
            button(ButtonAction::Toggle),
            button(ButtonAction::Flash),
            slider(SliderMode::Playback),
            slider(SliderMode::Submaster),
            (WidgetKind::Knob, None),
            (WidgetKind::CueList, None),
            (WidgetKind::Animation, None),
        ];
        let not_using = [
            button(ButtonAction::Blackout),
            button(ButtonAction::StopAll),
            button(ButtonAction::TapTempo),
            button(ButtonAction::ResetFocus),
            button(ButtonAction::RecallFocus),
            slider(SliderMode::GrandMaster),
            slider(SliderMode::Channel),
            button(ButtonAction::ReleaseBank),
            button(ButtonAction::ReleaseAll),
            button(ButtonAction::Palette),
            button(ButtonAction::PaletteFlash),
            (WidgetKind::Knob, Some(AreaId(1))),
            (WidgetKind::XyPad, None),
            (WidgetKind::SpeedDial, None),
            (WidgetKind::Label, None),
            (WidgetKind::Clock, None),
            (frame, None),
            (solo, None),
        ];
        for (kind, area) in using {
            assert!(kind.uses_function(area), "{kind:?} {area:?}");
        }
        for (kind, area) in not_using {
            assert!(!kind.uses_function(area), "{kind:?} {area:?}");
        }
    }

    #[test]
    fn blackout_buttons_follow_the_blackout_only() {
        let blackout = widget(button(ButtonAction::Blackout));
        let own = [running(SCENE, None, false)];
        assert_eq!(
            widget_light(&blackout, false, &own, &[], &TempoStatus::default()),
            WidgetLight::Off
        );
        assert_eq!(
            widget_light(&blackout, true, &[], &[], &TempoStatus::default()),
            WidgetLight::On
        );
    }

    #[test]
    fn palette_buttons_light_while_applied_only() {
        let own = [running(SCENE, None, false)];
        for action in [ButtonAction::Palette, ButtonAction::PaletteFlash] {
            let w = widget(button(action));
            assert_eq!(
                widget_light(&w, true, &own, &[], &TempoStatus::default()),
                WidgetLight::Off
            );
            assert_eq!(
                widget_light(&w, false, &[], &[w.id], &TempoStatus::default()),
                WidgetLight::On
            );
            assert_eq!(
                widget_light(&w, false, &[], &[WidgetId(2)], &TempoStatus::default()),
                WidgetLight::Off
            );
        }
        let toggle = widget(button(ButtonAction::Toggle));
        assert_eq!(
            widget_light(&toggle, false, &[], &[toggle.id], &TempoStatus::default()),
            WidgetLight::Off
        );
    }

    #[test]
    fn a_resume_sync_button_shows_what_the_chosen_source_does() {
        let w = widget(button(ButtonAction::ResumeSync));
        let light = |sync, held, source| {
            let tempo = TempoStatus {
                sync,
                held,
                source,
                ..TempoStatus::default()
            };
            widget_light(&w, false, &[], &[], &tempo)
        };
        use crate::runtime::{SyncSource, TempoSource};
        assert_eq!(
            light(SyncSource::Tap, false, TempoSource::Tap),
            WidgetLight::Off
        );
        assert_eq!(
            light(SyncSource::Link, false, TempoSource::Internal),
            WidgetLight::Off
        );
        assert_eq!(
            light(SyncSource::Link, false, TempoSource::Link),
            WidgetLight::On
        );
        assert_eq!(
            light(SyncSource::Link, true, TempoSource::Tap),
            WidgetLight::Paused
        );
    }
}
