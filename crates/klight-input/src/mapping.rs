//! Translation of input events into commands, using the mappings stored in
//! the show. Includes soft takeover for faders and knobs.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use klight_model::input_map::{InputMessage, InputTarget};
use klight_model::vc::{fader_from_speed, speed_from_fader, FramePage, SliderMode, WidgetKind};
use klight_model::{
    AnimationControl, Command, FunctionId, FunctionKind, RuntimeSnapshot, Show, WidgetId,
};

use crate::dj::DjControls;
use crate::midi::MidiEvent;

/// A device-independent input event.
#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    Midi(MidiEvent),
    /// A button of DJ software pressed or released (OS2L).
    Os2lButton {
        name: String,
        page: String,
        on: bool,
    },
    /// A command of DJ software with its value, normalised (OS2L).
    Os2lCmd {
        id: u32,
        value: f32,
    },
    /// A key of a client's keyboard pressed or released (SPEC §10.4).
    Key {
        code: String,
        ctrl: bool,
        shift: bool,
        alt: bool,
        down: bool,
    },
    /// The software of a control went away while it may have been holding
    /// something: whatever the control holds is let go, and nothing else.
    Gone(InputMessage),
}

impl InputEvent {
    /// The mapping key and normalised value (0..=1) of the event.
    pub fn key_value(&self) -> Option<(InputMessage, f32)> {
        match self {
            InputEvent::Midi(MidiEvent::NoteOn {
                channel,
                note,
                velocity,
            }) => Some((
                InputMessage::MidiNote {
                    channel: *channel,
                    note: *note,
                },
                f32::from(*velocity) / 127.0,
            )),
            InputEvent::Midi(MidiEvent::NoteOff { channel, note, .. }) => Some((
                InputMessage::MidiNote {
                    channel: *channel,
                    note: *note,
                },
                0.0,
            )),
            InputEvent::Midi(MidiEvent::ControlChange {
                channel,
                controller,
                value,
            }) => Some((
                InputMessage::MidiCc {
                    channel: *channel,
                    controller: *controller,
                },
                f32::from(*value) / 127.0,
            )),
            InputEvent::Os2lButton { name, page, on } => Some((
                InputMessage::Os2lButton {
                    name: name.clone(),
                    page: page.clone(),
                },
                if *on { 1.0 } else { 0.0 },
            )),
            InputEvent::Key {
                code,
                ctrl,
                shift,
                alt,
                down,
            } => Some((
                InputMessage::Key {
                    code: code.clone(),
                    ctrl: *ctrl,
                    shift: *shift,
                    alt: *alt,
                },
                if *down { 1.0 } else { 0.0 },
            )),
            InputEvent::Os2lCmd { id, value } => value
                .is_finite()
                .then(|| (InputMessage::Os2lCmd { id: *id }, value.clamp(0.0, 1.0))),
            _ => None,
        }
    }
}

/// Soft takeover: a physical control only takes effect once it has "caught"
/// the current value, so a fader in the wrong position does not jump.
#[derive(Debug, Default, Clone)]
pub struct SoftTakeover {
    engaged: bool,
    last_input: Option<f32>,
    /// Target value seen at the previous event.
    last_seen: Option<f32>,
    /// Values sent that no snapshot has shown yet (plus the last one shown).
    /// The target value reaches us through a snapshot published after the
    /// command is applied, so it lags behind what was sent while the control
    /// moves fast. Snapshots show the sent values in order, so everything
    /// before the value a snapshot shows can never show up again and is
    /// dropped: an old value set again from elsewhere is not mistaken for
    /// ours.
    recent_sent: VecDeque<f32>,
}

/// Values closer than this count as "caught".
pub const TAKEOVER_TOLERANCE: f32 = 2.0 / 127.0;

/// Values we sent come back through the engine's 16-bit levels, so matching
/// them needs no tolerance beyond that quantisation (< 1e-5).
const SENT_MATCH: f32 = 1e-4;

/// How many sent values are remembered to recognise a lagging snapshot.
const RECENT_SENT: usize = 256;

impl SoftTakeover {
    /// Where the control is, if it has not caught `current` yet (it moved
    /// before, and its next message would not take effect): the position to
    /// show while it travels to the value. Changes nothing.
    pub fn waiting(&self, current: f32) -> Option<f32> {
        let input = self.last_input?;
        let engaged = self.engaged && !self.moved_elsewhere(current);
        (!engaged && (input - current).abs() > TAKEOVER_TOLERANCE).then_some(input)
    }

    /// Disengages: the next message takes effect only once it catches the
    /// target again (where the control is stays known).
    pub fn let_go(&mut self) {
        self.engaged = false;
        self.last_seen = None;
        self.recent_sent.clear();
    }

    /// Like [`waiting`](Self::waiting) for a control that will have to catch
    /// `current` whatever it was doing before.
    pub fn waiting_to_catch(&self, current: f32) -> Option<f32> {
        let input = self.last_input?;
        ((input - current).abs() > TAKEOVER_TOLERANCE).then_some(input)
    }

    /// Whether someone else moved the target since the last message: a change
    /// to a value we sent ourselves is only the snapshot catching up.
    fn moved_elsewhere(&self, current: f32) -> bool {
        let changed = self
            .last_seen
            .is_some_and(|seen| (seen - current).abs() > SENT_MATCH);
        changed
            && !self
                .recent_sent
                .iter()
                .any(|sent| (sent - current).abs() <= SENT_MATCH)
    }

    /// Returns the value to apply, or None while not engaged.
    pub fn feed(&mut self, input: f32, current: f32) -> Option<f32> {
        // Someone else moved the target: disengage.
        if self.engaged {
            let changed = self
                .last_seen
                .is_some_and(|seen| (seen - current).abs() > SENT_MATCH);
            if changed {
                match self
                    .recent_sent
                    .iter()
                    .position(|sent| (sent - current).abs() <= SENT_MATCH)
                {
                    Some(shown) => {
                        self.recent_sent.drain(..shown);
                    }
                    None => {
                        self.engaged = false;
                        self.recent_sent.clear();
                    }
                }
            }
        }
        if !self.engaged {
            let close = (input - current).abs() <= TAKEOVER_TOLERANCE;
            let crossed = self
                .last_input
                .is_some_and(|prev| (prev - current).signum() != (input - current).signum());
            if close || crossed {
                self.engaged = true;
                self.recent_sent.clear();
            }
        }
        self.last_input = Some(input);
        self.last_seen = Some(current);
        if self.engaged {
            if self.recent_sent.len() == RECENT_SENT {
                self.recent_sent.pop_front();
            }
            self.recent_sent.push_back(input);
            Some(input)
        } else {
            None
        }
    }
}

/// One takeover of a control: its device, its message and the target it is
/// remembered under (see [`takeover_id`]).
type TakeoverKey = (String, InputMessage, InputTarget);

/// Whether a target is a level a control has to catch before it moves it.
fn is_level(show: &Show, target: &InputTarget) -> bool {
    match target {
        InputTarget::GrandMaster => true,
        InputTarget::Widget { id } => show
            .virtual_console
            .find(*id)
            .is_some_and(|w| matches!(w.kind, WidgetKind::Slider { .. } | WidgetKind::Knob)),
        InputTarget::Animation { control, .. } => control.is_level(),
        _ => false,
    }
}

/// The takeovers a control needs, each with the targets that use it. Targets
/// that can be on screen at the same time need one each: what the control is
/// doing on one says nothing about another. Widgets that never are (on
/// different pages) share one, as the control drives whichever is showing.
fn takeovers_of<'a>(
    show: &'a Show,
    device: &str,
    message: &InputMessage,
) -> Vec<Vec<&'a InputTarget>> {
    let mut takeovers: Vec<Vec<&InputTarget>> = Vec::new();
    for m in &show.input_mappings {
        if m.device != device || m.message != *message || !is_level(show, &m.target) {
            continue;
        }
        let apart = |other: &&InputTarget| match (&m.target, *other) {
            (InputTarget::Widget { id: a }, InputTarget::Widget { id: b }) => {
                a == b || show.virtual_console.never_shown_together(*a, *b)
            }
            _ => false,
        };
        match takeovers.iter_mut().find(|t| t.iter().all(apart)) {
            Some(shared) => shared.push(&m.target),
            None => takeovers.push(vec![&m.target]),
        }
    }
    takeovers
}

/// What a takeover is remembered under: the first, in the order of targets, of
/// those sharing it. Its place among the takeovers of the control would not do,
/// as that changes when a mapping is removed or moved.
fn representative<'a>(takeover: &[&'a InputTarget]) -> Option<&'a InputTarget> {
    takeover.iter().copied().min()
}

/// What the takeover `target` uses is remembered under.
fn takeover_id(takeovers: &[Vec<&InputTarget>], target: &InputTarget) -> InputTarget {
    takeovers
        .iter()
        .find(|t| t.contains(&target))
        .and_then(|t| representative(t))
        .unwrap_or(target)
        .clone()
}

/// Stateful translator (soft takeover and button edges per control).
#[derive(Debug, Default)]
pub struct Mapper {
    takeover: BTreeMap<TakeoverKey, SoftTakeover>,
    pressed: BTreeMap<(String, InputMessage), bool>,
    /// The widgets each held control pressed: its release goes to exactly
    /// those, whatever page is showing by then.
    held: BTreeMap<(String, InputMessage), Vec<WidgetId>>,
    visible: VisibleSet,
    /// The values the layers below give the channel faders (from the core).
    levels: Vec<(WidgetId, f32)>,
    /// The channel fader each takeover is catching or driving, with the times
    /// it had lost its channels: another one, or one more, and the control
    /// has to catch up again.
    catching: BTreeMap<TakeoverKey, (WidgetId, u32)>,
    /// Buttons and commands of DJ software.
    dj: DjControls,
}

/// The command a control of a cue list widget sends: it steps through the
/// function it is bound to, or stops it.
pub(crate) fn step_command(
    show: &Show,
    widget: WidgetId,
    control: klight_model::input_map::StepControl,
) -> Option<Command> {
    let w = show.virtual_console.find(widget)?;
    if !matches!(w.kind, WidgetKind::CueList) {
        return None;
    }
    let id = w.bound_function()?;
    Some(match control {
        klight_model::input_map::StepControl::Previous => {
            Command::StepFunction { id, forward: false }
        }
        klight_model::input_map::StepControl::Next => Command::StepFunction { id, forward: true },
        klight_model::input_map::StepControl::Pause => Command::CuePause { id },
        klight_model::input_map::StepControl::Stop => Command::StopFunction { id },
    })
}

/// What Reset does on an animation widget: back to the saved effect for every
/// one of its patterns (just `fallback` when it has none).
pub(crate) fn reset_patterns(show: &Show, widget: WidgetId, fallback: FunctionId) -> Vec<Command> {
    let mut ids = show
        .virtual_console
        .find(widget)
        .map(klight_model::vc::Widget::patterns)
        .unwrap_or_default();
    if ids.is_empty() {
        ids.push(fallback);
    }
    ids.into_iter()
        .map(|id| Command::ResetEffectOverrides { id })
        .collect()
}

/// The effect an animation widget acts on (its selected pattern), with its kind.
pub(crate) fn animated<'a>(
    show: &'a Show,
    rt: &RuntimeSnapshot,
    widget: WidgetId,
) -> Option<(FunctionId, &'a FunctionKind)> {
    let w = show.virtual_console.find(widget)?;
    if !matches!(w.kind, WidgetKind::Animation) {
        return None;
    }
    let f = w.selected_pattern(&rt.state.pattern_selection)?;
    show.function(f).map(|func| (f, &func.kind))
}

fn widget_value(show: &Show, rt: &RuntimeSnapshot, id: WidgetId) -> f32 {
    show.virtual_console
        .find(id)
        .map(|w| match (&w.kind, w.bound_function()) {
            (
                WidgetKind::Slider {
                    mode: SliderMode::GrandMaster,
                },
                _,
            ) => rt.state.grand_master,
            // A speed fader sits where the function's speed is (1 when it
            // is not running).
            (
                WidgetKind::Slider {
                    mode: SliderMode::Speed,
                },
                Some(f),
            ) => fader_from_speed(
                rt.state
                    .active
                    .iter()
                    .find(|a| a.id == f)
                    .map_or(1.0, |a| a.speed),
            ),
            (_, Some(f)) => rt
                .state
                .active
                .iter()
                .find(|a| a.id == f)
                .map_or(0.0, |a| a.level),
            _ => 0.0,
        })
        .unwrap_or(0.0)
}

/// The widgets that are visible (on the current page of every ancestor
/// frame), rebuilt only when the snapshot or the pages change, not per
/// message.
#[derive(Debug, Default)]
pub struct VisibleSet {
    key: Option<(u64, Vec<FramePage>)>,
    set: BTreeSet<WidgetId>,
}

impl VisibleSet {
    pub fn refresh(&mut self, show: &Show, rt: &RuntimeSnapshot) -> &BTreeSet<WidgetId> {
        let fresh = matches!(&self.key, Some((seq, pages))
            if *seq == rt.seq && *pages == rt.state.frame_pages);
        if !fresh {
            self.set = show.virtual_console.visible(&rt.state.frame_pages);
            self.key = Some((rt.seq, rt.state.frame_pages.clone()));
        }
        &self.set
    }
}

/// Whether a mapping target acts now: widgets (and page buttons of a frame)
/// that are not visible are ignored.
pub fn target_is_live(target: &InputTarget, visible: &BTreeSet<WidgetId>) -> bool {
    match target {
        InputTarget::Widget { id }
        | InputTarget::FramePageNext { frame: id }
        | InputTarget::FramePagePrevious { frame: id }
        | InputTarget::FaderRelease { fader: id }
        | InputTarget::Animation { widget: id, .. }
        | InputTarget::StepList { widget: id, .. } => visible.contains(id),
        _ => true,
    }
}

/// A fader or knob widget whose physical control has not caught it yet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Waiting {
    pub widget: WidgetId,
    /// Where the physical control is (0..1).
    pub physical: f32,
}

/// The times a channel fader has lost its channels.
fn releases(rt: &RuntimeSnapshot, id: WidgetId) -> u32 {
    rt.state
        .faders
        .iter()
        .find(|f| f.widget == id)
        .map_or(0, |f| f.releases)
}

impl Mapper {
    pub fn new() -> Self {
        Self::default()
    }

    /// A control that was on a channel fader that is gone has nothing to do
    /// with a fader that comes back under its id.
    fn forget_gone_faders(&mut self, rt: &RuntimeSnapshot) {
        let takeover = &mut self.takeover;
        self.catching.retain(|key, (widget, _)| {
            let there = rt.state.faders.iter().any(|f| f.widget == *widget);
            if !there {
                if let Some(st) = takeover.get_mut(key) {
                    st.let_go();
                }
            }
            there
        });
    }

    /// What the layers below give each channel fader now
    /// (`EngineShared::fader_levels`).
    pub fn set_fader_levels(&mut self, levels: Vec<(WidgetId, f32)>) {
        self.levels = levels;
    }

    /// The value a control has to catch on a channel fader: the fader's own
    /// while it is taken, else the one its channel is given from below. For a
    /// control that has just caught it, while the snapshot that says so is on
    /// its way, it stays the value it caught: anything else would pass for a
    /// change made elsewhere once the snapshot shows an older value it sent.
    fn channel_value(&self, rt: &RuntimeSnapshot, key: &TakeoverKey, id: WidgetId) -> f32 {
        if let Some(f) = rt.state.faders.iter().find(|f| f.widget == id && f.taken) {
            return f.level;
        }
        if self.catching.get(key) == Some(&(id, releases(rt, id))) {
            let caught = self.takeover.get(key).filter(|st| st.engaged);
            if let Some(seen) = caught.and_then(|st| st.last_seen) {
                return seen;
            }
        }
        self.levels
            .iter()
            .find(|(w, _)| *w == id)
            .map_or(0.0, |(_, v)| *v)
    }

    /// The visible faders and knobs whose physical control has not caught up
    /// with them, with where each control is: the UI draws it so the operator
    /// sees how far to go. Changes no state.
    pub fn waiting(&mut self, show: &Show, rt: &RuntimeSnapshot) -> Vec<Waiting> {
        self.forget_gone_faders(rt);
        self.visible.refresh(show, rt);
        let visible = &self.visible.set;
        let mut out = Vec::new();
        for m in &show.input_mappings {
            let InputTarget::Widget { id } = &m.target else {
                continue;
            };
            if !visible.contains(id) || matches!(m.message, InputMessage::MidiNote { .. }) {
                continue;
            }
            let Some(w) = show.virtual_console.find(*id) else {
                continue;
            };
            if !matches!(w.kind, WidgetKind::Slider { .. } | WidgetKind::Knob) {
                continue;
            }
            let takeovers = takeovers_of(show, &m.device, &m.message);
            let remembered = takeover_id(&takeovers, &m.target);
            let key = (m.device.clone(), m.message.clone(), remembered);
            let physical = if w.is_channel_fader() {
                let current = self.channel_value(rt, &key, *id);
                let fresh = self.catching.get(&key) == Some(&(*id, releases(rt, *id)));
                self.takeover.get(&key).and_then(|st| {
                    if fresh {
                        st.waiting(current)
                    } else {
                        st.waiting_to_catch(current)
                    }
                })
            } else {
                let current = widget_value(show, rt, *id);
                // Coming from a channel fader, it has to catch this one.
                let from_channel = self.catching.contains_key(&key);
                self.takeover.get(&key).and_then(|st| {
                    if from_channel {
                        st.waiting_to_catch(current)
                    } else {
                        st.waiting(current)
                    }
                })
            };
            if let Some(physical) = physical {
                out.push(Waiting {
                    widget: *id,
                    physical,
                });
            }
        }
        out
    }

    /// A control comes back to the live after being held back (the learn of
    /// a sandbox): its next message has to catch the value first.
    pub fn let_go_control(&mut self, device: &str, message: &InputMessage) {
        for ((d, m, _), st) in &mut self.takeover {
            if d == device && m == message {
                st.let_go();
            }
        }
    }

    /// Forget takeover state (e.g. after a device reconnects).
    pub fn reset_device(&mut self, device: &str) {
        self.takeover.retain(|(d, ..), _| d != device);
        self.pressed.retain(|(d, _), _| d != device);
        self.catching.retain(|(d, ..), _| d != device);
        self.dj.reset_device(device);
    }

    /// A button of DJ software was told its light, which makes it a switch:
    /// from now on each of its messages is a press.
    pub fn light_told(&mut self, device: &str, button: InputMessage) {
        self.dj.light_told(device, button);
    }

    /// Whether a button of DJ software was told a light.
    pub fn is_switch(&self, device: &str, button: &InputMessage) -> bool {
        self.dj.is_switch(device, button)
    }

    /// The last connection of a device of DJ software closed: its buttons are
    /// not known to be switches any more.
    pub fn forget_lights(&mut self, device: &str) {
        self.dj.forget_lights(device);
    }

    /// All connections of DJ software were lost at once, with nothing said
    /// about them: the releases of what was held, by device.
    pub fn all_dj_gone(&mut self, show: &Show) -> Vec<(String, Vec<Command>)> {
        self.dj.all_gone(show)
    }

    pub fn translate(
        &mut self,
        show: &Show,
        rt: &RuntimeSnapshot,
        device: &str,
        event: &InputEvent,
    ) -> Vec<Command> {
        if let InputEvent::Gone(message) = event {
            return self.dj.gone(show, device, message);
        }
        let Some((key, value)) = event.key_value() else {
            return Vec::new();
        };
        if matches!(
            key,
            InputMessage::Os2lButton { .. } | InputMessage::Os2lCmd { .. }
        ) {
            let visible = self.visible.refresh(show, rt);
            return self.dj.translate(show, rt, visible, device, &key, value);
        }
        let mut out = Vec::new();
        self.visible.refresh(show, rt);
        let visible = &self.visible.set;
        let mut live_seen = false;
        // A control let go gives its release to the widgets it pressed, even
        // if their page is not showing any more (nothing is left held).
        let mut released: Vec<WidgetId> = Vec::new();
        if value < 0.5 {
            if let Some(ids) = self.held.remove(&(device.to_owned(), key.clone())) {
                for id in ids {
                    // A widget that is gone (another show was loaded) has
                    // nothing to release.
                    if show.virtual_console.find(id).is_some() {
                        out.push(Command::WidgetRelease { id });
                    }
                    released.push(id);
                }
            }
        }
        let takeovers = takeovers_of(show, device, &key);
        let ids: BTreeSet<&InputTarget> =
            takeovers.iter().filter_map(|t| representative(t)).collect();
        // A takeover the control no longer has is forgotten: if it comes back,
        // the control may be anywhere by then.
        let kept = |(d, m, id): &TakeoverKey| d != device || *m != key || ids.contains(id);
        self.takeover.retain(|k, _| kept(k));
        self.catching.retain(|k, _| kept(k));
        // The takeovers of this control that this message moves.
        let mut fed = BTreeSet::new();
        let takeover_key = |id| (device.to_owned(), key.clone(), id);
        // Whether this message presses the control or lets go of it, worked out
        // once: everything the control is mapped to acts on the same press.
        let pressed_now = value >= 0.5;
        let mut edges = None;
        let mut edge = |pressed: &mut BTreeMap<(String, InputMessage), bool>| {
            *edges.get_or_insert_with(|| {
                let control = (device.to_owned(), key.clone());
                let was = pressed.insert(control, pressed_now).unwrap_or(false);
                (pressed_now && !was, !pressed_now && was)
            })
        };
        for m in show
            .input_mappings
            .iter()
            .filter(|m| m.matches(device, &key))
        {
            if !target_is_live(&m.target, visible) {
                continue;
            }
            live_seen = true;
            let k = (device.to_owned(), key.clone());
            let is_button_like = matches!(
                key,
                InputMessage::MidiNote { .. } | InputMessage::Key { .. }
            ) || matches!(
                &m.target,
                InputTarget::TapTempo | InputTarget::Blackout | InputTarget::ResumeSync
            );
            match &m.target {
                InputTarget::FaderRelease { fader } => {
                    let holds_channels = show
                        .virtual_console
                        .find(*fader)
                        .is_some_and(|w| w.holds_channels());
                    if edge(&mut self.pressed).0 && holds_channels {
                        out.push(Command::ReleaseWidgetChannels { widget: *fader });
                    }
                }
                InputTarget::TapTempo => {
                    if edge(&mut self.pressed).0 {
                        out.push(Command::TapTempo);
                    }
                }
                InputTarget::ResumeSync => {
                    if edge(&mut self.pressed).0 {
                        out.push(Command::ResumeSync);
                    }
                }
                InputTarget::Blackout => {
                    if edge(&mut self.pressed).0 {
                        out.push(Command::SetBlackout {
                            on: !rt.state.blackout,
                        });
                    }
                }
                InputTarget::FramePageNext { frame } => {
                    if edge(&mut self.pressed).0 {
                        out.push(Command::FramePageNext { frame: *frame });
                    }
                }
                InputTarget::FramePagePrevious { frame } => {
                    if edge(&mut self.pressed).0 {
                        out.push(Command::FramePagePrevious { frame: *frame });
                    }
                }
                InputTarget::StepList { widget, control } => {
                    if edge(&mut self.pressed).0 {
                        out.extend(step_command(show, *widget, *control));
                    }
                }
                InputTarget::Animation { widget, control } => {
                    let Some((f, kind)) =
                        animated(show, rt, *widget).filter(|(_, kind)| control.applies_to(kind))
                    else {
                        continue;
                    };
                    let running = rt.state.active.iter().find(|a| a.id == f);
                    if !control.is_level() {
                        if edge(&mut self.pressed).0 {
                            out.push(match control {
                                AnimationControl::Reset => {
                                    out.extend(reset_patterns(show, *widget, f));
                                    continue;
                                }
                                _ if running.is_some() => Command::StopFunction { id: f },
                                _ => Command::StartFunction { id: f },
                            });
                        }
                        continue;
                    }
                    if is_button_like {
                        continue;
                    }
                    let current = if *control == AnimationControl::Speed {
                        fader_from_speed(running.map_or(1.0, |a| a.speed))
                    } else {
                        let o = rt.state.effect_overrides.iter().find(|o| o.function == f);
                        control.position(kind, o)
                    };
                    let id = takeover_id(&takeovers, &m.target);
                    fed.insert(id.clone());
                    let st = self.takeover.entry(takeover_key(id)).or_default();
                    let Some(v) = st.feed(value, current) else {
                        continue;
                    };
                    match control.override_at(v) {
                        Some(value) => out.push(Command::SetEffectOverride { id: f, value }),
                        // Only a running function has a speed.
                        None if running.is_some() => out.push(Command::SetFunctionSpeed {
                            id: f,
                            speed: speed_from_fader(v),
                        }),
                        None => {}
                    }
                }
                InputTarget::GrandMaster => {
                    let id = takeover_id(&takeovers, &m.target);
                    fed.insert(id.clone());
                    let st = self.takeover.entry(takeover_key(id)).or_default();
                    if let Some(v) = st.feed(value, rt.state.grand_master) {
                        out.push(Command::SetGrandMaster { level: v });
                    }
                }
                InputTarget::Widget { id } => {
                    let Some(w) = show.virtual_console.find(*id) else {
                        continue;
                    };
                    match &w.kind {
                        WidgetKind::Slider { .. } | WidgetKind::Knob if !is_button_like => {
                            let remembered = takeover_id(&takeovers, &m.target);
                            fed.insert(remembered.clone());
                            let t = takeover_key(remembered);
                            let current = if w.is_channel_fader() {
                                let now = (*id, releases(rt, *id));
                                if self.catching.insert(t.clone(), now) != Some(now) {
                                    self.takeover.entry(t.clone()).or_default().let_go();
                                }
                                self.channel_value(rt, &t, *id)
                            } else {
                                // Back from a channel fader: what engaged it
                                // there says nothing about this one.
                                if self.catching.remove(&t).is_some() {
                                    self.takeover.entry(t.clone()).or_default().let_go();
                                }
                                widget_value(show, rt, *id)
                            };
                            let st = self.takeover.entry(t).or_default();
                            if let Some(v) = st.feed(value, current) {
                                out.push(Command::WidgetSetValue { id: *id, value: v });
                            }
                        }
                        WidgetKind::SpeedDial if !is_button_like => {
                            // CC maps 0..127 to 40..240 BPM.
                            out.push(Command::WidgetSetValue {
                                id: *id,
                                value: 40.0 + value * 200.0,
                            });
                        }
                        _ => {
                            let (down, up) = edge(&mut self.pressed);
                            if down {
                                out.push(Command::WidgetPress { id: *id });
                                self.held.entry(k.clone()).or_default().push(*id);
                            } else if up && released.is_empty() {
                                out.push(Command::WidgetRelease { id: *id });
                            }
                        }
                    }
                }
            }
        }
        // The control moved without driving these (their widgets are not
        // showing): it has to catch them again, from where it is now.
        for &id in ids.iter().filter(|id| !fed.contains(**id)) {
            let st = self.takeover.entry(takeover_key(id.clone())).or_default();
            st.let_go();
            st.last_input = Some(value);
        }
        if !live_seen && value < 0.5 {
            // Nothing acts on this control now: forget that it was held.
            self.pressed.remove(&(device.to_owned(), key));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The engine value reaches the mapper through a snapshot published a
    /// little later than the command, so while a fader moves fast the
    /// observed value lags behind what was sent. That is not "someone else
    /// moved it": the control must stay engaged.
    #[test]
    fn soft_takeover_survives_lagging_snapshot() {
        let mut st = SoftTakeover::default();
        assert_eq!(st.feed(1.0, 1.0), Some(1.0));
        let inputs: Vec<f32> = (1..=100).map(|i| 1.0 - i as f32 / 127.0).collect();
        for lag in [1_usize, 4, 10] {
            for (i, &input) in inputs.iter().enumerate() {
                let seen = if i >= lag {
                    inputs.get(i - lag).copied().unwrap_or(1.0)
                } else {
                    1.0
                };
                assert_eq!(st.feed(input, seen), Some(input), "lag {lag}, step {i}");
            }
            // Back to the top, still lagging.
            assert_eq!(st.feed(1.0, 1.0), Some(1.0));
        }
    }

    /// Regression: after a full sweep every common value had been sent, so a
    /// value set from the UI looked like ours and the fader stayed engaged,
    /// making the target jump on the next move.
    #[test]
    fn soft_takeover_lets_go_after_a_sweep_when_set_elsewhere() {
        let mut st = SoftTakeover::default();
        let mut seen = 0.0;
        let sweep = (0..=127).chain((51..127).rev()).map(|i| i as f32 / 127.0);
        for input in sweep {
            assert_eq!(st.feed(input, seen), Some(input));
            seen = input;
        }
        // Fader parked at 51/127; the operator sets full from the UI.
        assert_eq!(st.feed(50.0 / 127.0, 1.0), None);
    }

    /// A fader reversing while snapshots lag sends the same value twice; the
    /// older one being shown must not discard the values sent after it.
    #[test]
    fn soft_takeover_survives_reversal_with_lag() {
        let mut st = SoftTakeover::default();
        assert_eq!(st.feed(0.5, 0.5), Some(0.5));
        let sent = [0.51_f32, 0.52, 0.51, 0.5, 0.51];
        let shown = [0.5_f32, 0.5, 0.51, 0.52, 0.51];
        for (input, current) in sent.into_iter().zip(shown) {
            assert_eq!(st.feed(input, current), Some(input), "{input} {current}");
        }
    }

    /// The engine stores levels in 16 bits; what it reports back must still
    /// match every value a 7-bit control sends.
    #[test]
    fn engine_level_quantisation_matches_sent_values() {
        for i in 0..=127_u8 {
            let sent = f32::from(i) / 127.0;
            let back = f32::from(klight_fixtures::convert::unit_to16(sent)) / 65535.0;
            assert!((back - sent).abs() <= SENT_MATCH, "{i}");
        }
    }

    #[test]
    fn soft_takeover_waits_for_catch() {
        let mut st = SoftTakeover::default();
        // Current value 0.5; fader at 0.0 moving up.
        assert_eq!(st.feed(0.0, 0.5), None);
        assert_eq!(st.feed(0.3, 0.5), None);
        assert_eq!(st.feed(0.6, 0.5), Some(0.6)); // crossed
        assert_eq!(st.feed(0.7, 0.6), Some(0.7));
        // Value changed elsewhere (UI): disengage.
        assert_eq!(st.feed(0.72, 0.1), None);
        assert_eq!(st.feed(0.11, 0.1), Some(0.11));
    }

    #[test]
    fn a_control_not_caught_yet_shows_where_it_is() {
        let mut st = SoftTakeover::default();
        // Never moved: nothing is known about its position.
        assert_eq!(st.waiting(0.5), None);
        // At 0.0 while the target is at 0.5: waiting, and it follows the fader.
        assert_eq!(st.feed(0.0, 0.5), None);
        assert_eq!(st.waiting(0.5), Some(0.0));
        assert_eq!(st.feed(0.3, 0.5), None);
        assert_eq!(st.waiting(0.5), Some(0.3));
        // Caught: nothing to show any more, and asking changes nothing.
        assert_eq!(st.feed(0.6, 0.5), Some(0.6));
        assert_eq!(st.waiting(0.6), None);
        assert_eq!(st.feed(0.7, 0.6), Some(0.7));
    }

    #[test]
    fn a_control_engaged_on_another_target_waits_for_the_new_one() {
        let mut st = SoftTakeover::default();
        assert_eq!(st.feed(0.5, 0.5), Some(0.5));
        // The page changed: the widget now showing is at 0.9 and the fader has
        // not moved since, so it shows already, before the next message.
        assert_eq!(st.waiting(0.9), Some(0.5));
        // A value we sent ourselves coming back is not "elsewhere".
        assert_eq!(st.feed(0.51, 0.5), Some(0.51));
        assert_eq!(st.waiting(0.5), None);
        // Close enough to catch on its next message: no ghost.
        let mut st = SoftTakeover::default();
        assert_eq!(st.feed(0.5, 0.5), Some(0.5));
        assert_eq!(st.waiting(0.51), None);
    }

    #[test]
    fn a_mapped_resume_sync_key_resumes_once_per_press() {
        use klight_model::input_map::InputMapping;
        use klight_model::MappingId;
        let message = InputMessage::MidiNote {
            channel: 0,
            note: 5,
        };
        let mut show = Show::new("t");
        show.input_mappings = vec![InputMapping {
            id: MappingId(1),
            device: "pad".into(),
            message,
            target: InputTarget::ResumeSync,
        }];
        let rt = RuntimeSnapshot::default();
        let mut mapper = Mapper::new();
        let mut send = |velocity| {
            mapper.translate(
                &show,
                &rt,
                "pad",
                &InputEvent::Midi(MidiEvent::NoteOn {
                    channel: 0,
                    note: 5,
                    velocity,
                }),
            )
        };
        assert_eq!(send(127), vec![Command::ResumeSync]);
        assert_eq!(send(127), vec![]);
        assert_eq!(send(0), vec![]);
    }
}
