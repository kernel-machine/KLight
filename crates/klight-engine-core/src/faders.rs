//! Channel faders: their bindings resolved to DMX addresses, and the fader
//! banks. Pure functions of the show, used by the engine and, through the wasm
//! crate, by the UI.

use klight_model::inspect::{ChannelChoice, FixtureChannelChoice};
use klight_model::vc::{
    ButtonAction, ChannelBinding, DuplicateStep, FaderBankBinding, SliderMode, VirtualConsole,
    Widget, WidgetKind, WidgetProps, MAX_BANK_FADERS,
};
use klight_model::{
    Attribute, FixtureId, FunctionId, GroupId, Show, TimeValue, WidgetId, UNIVERSE_SIZE,
};

use crate::compile::{CompiledFixture, CompiledShow, NO_ADDR};

/// A DMX channel a fader drives: one byte, or a 16-bit pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaderTarget {
    pub universe: klight_model::UniverseId,
    /// 0-based address.
    pub coarse: u16,
    /// The fine byte of a pair, or [`NO_ADDR`].
    pub fine: u16,
}

/// Which bytes of a logical channel a target is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelBytes {
    Coarse,
    Fine,
    Both,
}

/// The logical channel behind a target, to know what the layers give it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Underneath {
    pub channel: u32,
    pub bytes: ChannelBytes,
}

/// A channel fader of the console, as the tick uses it.
#[derive(Debug, Clone)]
pub struct CompiledFader {
    pub widget: WidgetId,
    pub targets: Vec<FaderTarget>,
    /// The tilt channels of a position pad (its `targets` are the pan ones);
    /// empty for a fader.
    pub tilt: Vec<FaderTarget>,
    /// What the first target is (`None`: a raw address nothing is patched on,
    /// or a position pad, which has no single value below it).
    pub underneath: Option<Underneath>,
    pub release_fade: TimeValue,
}

impl CompiledFader {
    /// Every channel it drives: its targets, and the tilt of a position pad.
    pub fn drives(&self) -> impl Iterator<Item = &FaderTarget> {
        self.targets.iter().chain(&self.tilt)
    }
}

/// What a binding drives.
#[derive(Debug, Default)]
pub struct Resolution {
    pub targets: Vec<FaderTarget>,
    pub underneath: Option<Underneath>,
    /// Names of the lights of a group without the channel.
    pub left_out: Vec<String>,
}

fn playable<'a>(
    show: &Show,
    compiled: &'a CompiledShow,
    fixture: FixtureId,
) -> Result<&'a CompiledFixture, String> {
    if show.fixture(fixture).is_none() {
        return Err(format!("there is no fixture {}", fixture.0));
    }
    compiled
        .fixture_index
        .get(&fixture)
        .and_then(|&i| compiled.fixtures.get(i as usize))
        .ok_or_else(|| format!("fixture {} cannot be played", fixture.0))
}

/// The target of slot `slot` of a fixture (both bytes of a 16-bit channel).
fn slot_target(
    compiled: &CompiledShow,
    fixture: &CompiledFixture,
    slot: usize,
) -> Option<(FaderTarget, Underneath)> {
    let channel = fixture
        .first_channel
        .checked_add(u32::try_from(slot).ok()?)?;
    let lc = compiled.channels.get(channel as usize)?;
    let universe = *compiled.universes.get(usize::from(lc.universe))?;
    let bytes = if lc.fine == NO_ADDR {
        ChannelBytes::Coarse
    } else {
        ChannelBytes::Both
    };
    Some((
        FaderTarget {
            universe,
            coarse: lc.coarse,
            fine: lc.fine,
        },
        Underneath { channel, bytes },
    ))
}

/// The slot of the `index`-th channel with `attribute` of a head.
fn head_slot(
    fixture: &CompiledFixture,
    head: u16,
    attribute: Attribute,
    index: u16,
) -> Option<u16> {
    let h = fixture.profile.heads.get(usize::from(head))?;
    h.slots
        .iter()
        .copied()
        .filter(|&s| {
            fixture
                .profile
                .slots
                .get(usize::from(s))
                .is_some_and(|s| s.attribute == attribute)
        })
        .nth(usize::from(index))
}

/// The DMX channels a binding drives.
pub fn resolve(
    show: &Show,
    compiled: &CompiledShow,
    binding: &ChannelBinding,
) -> Result<Resolution, String> {
    let mut out = Resolution::default();
    match *binding {
        ChannelBinding::FixtureChannel { fixture, channel } => {
            let f = playable(show, compiled, fixture)?;
            let slots = &f.profile.slots;
            let (target, underneath) =
                if let Some(i) = slots.iter().position(|s| s.offset == channel) {
                    slot_target(compiled, f, i)
                } else {
                    // The fine byte of a pair, on its own.
                    slots
                        .iter()
                        .position(|s| s.fine == Some(channel))
                        .and_then(|i| slot_target(compiled, f, i))
                        .map(|(t, u)| {
                            (
                                FaderTarget {
                                    coarse: t.fine,
                                    fine: NO_ADDR,
                                    ..t
                                },
                                Underneath {
                                    bytes: ChannelBytes::Fine,
                                    ..u
                                },
                            )
                        })
                }
                .ok_or_else(|| {
                    format!(
                        "fixture {} has no channel {}",
                        fixture.0,
                        u32::from(channel) + 1
                    )
                })?;
            out.targets.push(target);
            out.underneath = Some(underneath);
        }
        ChannelBinding::GroupChannel {
            group,
            attribute,
            index,
        } => {
            let g = show
                .group(group)
                .ok_or_else(|| format!("there is no group {}", group.0))?;
            for m in &g.members {
                let found = playable(show, compiled, m.fixture).ok().and_then(|f| {
                    let slot = head_slot(f, m.head, attribute, index)?;
                    slot_target(compiled, f, usize::from(slot))
                });
                match found {
                    // Heads may share a channel of the whole fixture.
                    Some((t, u)) => {
                        if !out.targets.contains(&t) {
                            out.underneath.get_or_insert(u);
                            out.targets.push(t);
                        }
                    }
                    None => {
                        let name = show
                            .fixture(m.fixture)
                            .map_or_else(|| m.fixture.0.to_string(), |f| f.name.clone());
                        if !out.left_out.contains(&name) {
                            out.left_out.push(name);
                        }
                    }
                }
            }
            if out.targets.is_empty() {
                return Err(format!(
                    "no light of group {} has that {attribute:?} channel",
                    group.0
                ));
            }
        }
        ChannelBinding::Raw { universe, address } => {
            let u = compiled
                .universe_index(universe)
                .ok_or_else(|| format!("there is no universe {}", universe.0))?;
            if address == 0 || usize::from(address) > UNIVERSE_SIZE {
                return Err("a DMX address is between 1 and 512".into());
            }
            let a = address - 1;
            out.targets.push(FaderTarget {
                universe,
                coarse: a,
                fine: NO_ADDR,
            });
            out.underneath = compiled
                .channels
                .iter()
                .enumerate()
                .filter(|(_, c)| usize::from(c.universe) == u)
                .find_map(|(i, c)| {
                    let bytes = if c.coarse == a {
                        ChannelBytes::Coarse
                    } else if c.fine == a {
                        ChannelBytes::Fine
                    } else {
                        return None;
                    };
                    Some(Underneath {
                        channel: u32::try_from(i).ok()?,
                        bytes,
                    })
                });
        }
    }
    Ok(out)
}

/// The channel faders of the console, resolved; what cannot be is warned of
/// (the fader stays, driving nothing).
pub(crate) fn compile_faders(show: &Show, compiled: &mut CompiledShow) {
    let mut faders = Vec::new();
    let mut warnings = Vec::new();
    show.virtual_console.for_each(&mut |w| {
        if !w.holds_channels() {
            return;
        }
        let mut resolve_or_warn = |binding: Option<&ChannelBinding>| match binding {
            None => Resolution::default(),
            Some(binding) => resolve(show, compiled, binding).unwrap_or_else(|e| {
                warnings.push(format!("console fader {}: {e}", w.id.0));
                Resolution::default()
            }),
        };
        let (resolution, tilt) = match (w.is_position_pad(), w.props.group) {
            (true, Some(group)) => {
                let axis = |attribute| ChannelBinding::GroupChannel {
                    group,
                    attribute,
                    index: 0,
                };
                (
                    resolve_or_warn(Some(&axis(Attribute::Pan))),
                    resolve_or_warn(Some(&axis(Attribute::Tilt))),
                )
            }
            _ => (
                resolve_or_warn(w.props.channel.as_ref()),
                Resolution::default(),
            ),
        };
        for r in [&resolution, &tilt] {
            if !r.left_out.is_empty() {
                warnings.push(format!(
                    "console fader {}: without that channel: {}",
                    w.id.0,
                    r.left_out.join(", ")
                ));
            }
        }
        // A pad moves nothing unless it can set both axes.
        let (targets, tilt, underneath) = if !w.is_position_pad() {
            (resolution.targets, tilt.targets, resolution.underneath)
        } else if resolution.targets.is_empty() || tilt.targets.is_empty() {
            (Vec::new(), Vec::new(), None)
        } else {
            (resolution.targets, tilt.targets, None)
        };
        faders.push(CompiledFader {
            widget: w.id,
            targets,
            tilt,
            underneath,
            release_fade: w.props.release_fade,
        });
    });
    compiled.faders = faders;
    for w in warnings {
        compiled.warn(w);
    }
}

/// The groups a position pad can drive: those with lights that have both pan
/// and tilt.
pub fn position_pad_groups(show: &Show, compiled: &CompiledShow) -> Vec<GroupId> {
    show.groups
        .iter()
        .map(|g| g.id)
        .filter(|&group| {
            [Attribute::Pan, Attribute::Tilt]
                .into_iter()
                .all(|attribute| {
                    let binding = ChannelBinding::GroupChannel {
                        group,
                        attribute,
                        index: 0,
                    };
                    resolve(show, compiled, &binding).is_ok_and(|r| !r.targets.is_empty())
                })
        })
        .collect()
}

// ---------------------------------------------------------------- choices

fn channel_name(show: &Show, fixture: &CompiledFixture, slot: u16) -> String {
    fixture
        .profile
        .slots
        .get(usize::from(slot))
        .and_then(|s| {
            show.definitions
                .get(fixture.definition)?
                .channels
                .get(usize::from(s.channel))
        })
        .map_or_else(String::new, |c| c.name.clone())
}

/// The channels of the heads of a group, in the order they first appear.
pub fn channel_choices(show: &Show, compiled: &CompiledShow, group: GroupId) -> Vec<ChannelChoice> {
    let mut out: Vec<ChannelChoice> = Vec::new();
    let Some(group) = show.group(group) else {
        return out;
    };
    for m in &group.members {
        let Ok(f) = playable(show, compiled, m.fixture) else {
            continue;
        };
        let Some(head) = f.profile.heads.get(usize::from(m.head)) else {
            continue;
        };
        let mut seen: Vec<Attribute> = Vec::new();
        for &slot in &head.slots {
            let Some(attribute) = f.profile.slots.get(usize::from(slot)).map(|s| s.attribute)
            else {
                continue;
            };
            let index =
                u16::try_from(seen.iter().filter(|&&a| a == attribute).count()).unwrap_or(u16::MAX);
            seen.push(attribute);
            if attribute == Attribute::NoFunction {
                continue;
            }
            match out
                .iter_mut()
                .find(|c| c.attribute == attribute && c.index == index)
            {
                Some(c) => c.lights = c.lights.saturating_add(1),
                None => out.push(ChannelChoice {
                    attribute,
                    index,
                    name: channel_name(show, f, slot),
                    lights: 1,
                }),
            }
        }
    }
    out
}

/// The channels of a fixture in mode order.
pub fn fixture_channels(
    show: &Show,
    compiled: &CompiledShow,
    fixture: FixtureId,
) -> Vec<FixtureChannelChoice> {
    let Ok(f) = playable(show, compiled, fixture) else {
        return Vec::new();
    };
    f.profile
        .slots
        .iter()
        .enumerate()
        .map(|(i, s)| FixtureChannelChoice {
            channel: s.offset,
            name: channel_name(show, f, u16::try_from(i).unwrap_or(u16::MAX)),
            wide: s.fine.is_some(),
        })
        .collect()
}

// ---------------------------------------------------------------- names

/// What a slider is called when it moves nothing with a name.
const PLAIN_LABEL: &str = "Fader";

/// A label nobody chose: empty, "Fader" or "Fader N".
fn is_plain(label: &str) -> bool {
    label.is_empty()
        || label.strip_prefix(PLAIN_LABEL).is_some_and(|rest| {
            rest.is_empty()
                || rest
                    .strip_prefix(' ')
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
}

/// What a slider moves, as far as its name goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Moves {
    Nothing,
    Channel(ChannelBinding),
    Function(FunctionId),
}

fn moves(w: &Widget) -> Moves {
    match w.kind {
        WidgetKind::Slider {
            mode: SliderMode::Channel,
        } => w.props.channel.map_or(Moves::Nothing, Moves::Channel),
        WidgetKind::Slider { .. } => w.bound_function().map_or(Moves::Nothing, Moves::Function),
        _ => Moves::Nothing,
    }
}

/// The name of a channel of a fixture: with its place in the mode when two
/// have the same, "Channel N" without one.
fn channel_label(channels: &[FixtureChannelChoice], c: &FixtureChannelChoice) -> String {
    let place = u32::from(c.channel) + 1;
    if c.name.is_empty() {
        format!("Channel {place}")
    } else if channels.iter().filter(|o| o.name == c.name).count() > 1 {
        format!("{} ({place})", c.name)
    } else {
        c.name.clone()
    }
}

/// The head of a fixture as a bank tells it from the others.
fn head_name(fixture: &str, head: u32) -> String {
    format!("{fixture} \u{b7} {}", head + 1)
}

/// The names of a channel of a fixture: the one a slider takes, then those a
/// bank gives its faders.
fn fixture_channel_names(
    show: &Show,
    compiled: &CompiledShow,
    fixture: FixtureId,
    channel: u16,
) -> Vec<String> {
    let Ok(f) = playable(show, compiled, fixture) else {
        return Vec::new();
    };
    let slots = &f.profile.slots;
    let Some((slot, s)) = slots
        .iter()
        .enumerate()
        .find(|(_, s)| s.offset == channel || s.fine == Some(channel))
    else {
        return Vec::new();
    };
    let channels = fixture_channels(show, compiled, fixture);
    let Some(choice) = channels.iter().find(|c| c.channel == s.offset) else {
        return Vec::new();
    };
    let mut label = channel_label(&channels, choice);
    if s.offset != channel {
        label.push_str(" (fine)");
    }
    let name = fixture_name(show, fixture);
    let mut out = vec![format!("{name} \u{b7} {label}"), label, name.clone()];
    out.extend(
        (0u32..)
            .zip(&f.profile.heads)
            .filter(|(_, h)| h.slots.iter().any(|&i| usize::from(i) == slot))
            .map(|(head, _)| head_name(&name, head)),
    );
    out
}

/// The names of what a slider moves: the first is the one it takes, the
/// others are what a bank may have called it. Empty when it has none.
fn names(show: &Show, compiled: &CompiledShow, moves: Moves) -> Vec<String> {
    let mut out = match moves {
        Moves::Nothing => Vec::new(),
        Moves::Function(id) => show
            .function(id)
            .map(|f| f.name.clone())
            .into_iter()
            .collect(),
        Moves::Channel(ChannelBinding::FixtureChannel { fixture, channel }) => {
            fixture_channel_names(show, compiled, fixture, channel)
        }
        Moves::Channel(ChannelBinding::GroupChannel {
            group,
            attribute,
            index,
        }) => show
            .group(group)
            .map(|g| {
                let channel = group_items(show, compiled, group, attribute, index)
                    .ok()
                    .and_then(|items| items.title)
                    .unwrap_or_else(|| attribute_name(attribute));
                format!("{} \u{b7} {channel}", g.name)
            })
            .into_iter()
            .collect(),
        Moves::Channel(ChannelBinding::Raw { universe, address }) => {
            vec![format!("DMX {}.{address}", universe.0)]
        }
    };
    out.retain(|name| !name.is_empty());
    out
}

/// Names the sliders of `console` that move something else than in the show:
/// those whose label nobody chose, and that this edit does not relabel.
pub fn name_faders(show: &Show, compiled: &CompiledShow, console: &mut VirtualConsole) {
    fn walk(show: &Show, compiled: &CompiledShow, widgets: &mut [Widget]) {
        for w in widgets {
            walk(show, compiled, &mut w.children);
            if !matches!(w.kind, WidgetKind::Slider { .. }) {
                continue;
            }
            let before = show.virtual_console.find(w.id);
            let moved = before.map_or(Moves::Nothing, moves);
            let now = moves(w);
            let label = &w.props.label;
            if now == moved || before.is_some_and(|b| b.props.label != *label) {
                continue;
            }
            if is_plain(label) || names(show, compiled, moved).contains(label) {
                w.props.label = names(show, compiled, now)
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| PLAIN_LABEL.into());
            }
        }
    }
    walk(show, compiled, &mut console.widgets);
}

// ---------------------------------------------------------------- duplicates

/// Label of a button nobody has named yet.
const DEFAULT_BUTTON_LABEL: &str = "Button";

/// The attribute of the channel at `offset` of a fixture, and which of the
/// channels with that attribute of its head it is (as `GroupChannel` counts).
fn channel_attribute(fixture: &CompiledFixture, offset: u16) -> Option<(Attribute, u16)> {
    let slot = fixture
        .profile
        .slots
        .iter()
        .position(|s| s.offset == offset)?;
    let attribute = fixture.profile.slots.get(slot)?.attribute;
    let slot = u16::try_from(slot).ok()?;
    let head = fixture
        .profile
        .heads
        .iter()
        .find(|h| h.slots.contains(&slot))?;
    let occurrence = head
        .slots
        .iter()
        .take_while(|&&s| s != slot)
        .filter(|&&s| {
            fixture
                .profile
                .slots
                .get(usize::from(s))
                .is_some_and(|c| c.attribute == attribute)
        })
        .count();
    Some((attribute, u16::try_from(occurrence).ok()?))
}

/// The bindings of the `count` copies of a fader bound to `binding`, each one
/// step further than the one before, or why there are not that many.
pub(crate) fn next_bindings(
    show: &Show,
    compiled: &CompiledShow,
    binding: &ChannelBinding,
    step: &DuplicateStep,
    count: u16,
) -> Result<Vec<ChannelBinding>, String> {
    let wanted = usize::from(count);
    let take = |all: Vec<ChannelBinding>, at: usize, what: &str| {
        let later: Vec<_> = all.into_iter().skip(at.saturating_add(1)).collect();
        if later.len() < wanted {
            return Err(format!(
                "more copies than there are {what} after this one ({} left)",
                later.len()
            ));
        }
        Ok(later.into_iter().take(wanted).collect())
    };
    match (step, binding) {
        (DuplicateStep::None, b) => Ok(vec![*b; wanted]),
        (DuplicateStep::NextFunction, b) => Ok(vec![*b; wanted]),
        (DuplicateStep::NextChannel, &ChannelBinding::FixtureChannel { fixture, channel }) => {
            playable(show, compiled, fixture)?;
            let all: Vec<_> = fixture_channels(show, compiled, fixture)
                .iter()
                .map(|c| ChannelBinding::FixtureChannel {
                    fixture,
                    channel: c.channel,
                })
                .collect();
            let at = all
                .iter()
                .position(|b| *b == *binding)
                .ok_or_else(|| format!("channel {} is not a channel to step from", channel + 1))?;
            take(all, at, "channels")
        }
        (DuplicateStep::NextChannel, &ChannelBinding::Raw { universe, address }) => {
            let last = usize::from(address).saturating_add(wanted);
            if last > klight_model::UNIVERSE_SIZE {
                return Err(format!(
                    "more copies than there are addresses after {address} (up to {})",
                    klight_model::UNIVERSE_SIZE
                ));
            }
            Ok((1..=count)
                .map(|i| ChannelBinding::Raw {
                    universe,
                    address: address.saturating_add(i),
                })
                .collect())
        }
        (DuplicateStep::NextChannel, ChannelBinding::GroupChannel { .. }) => {
            Err("a group fader drives every member already: there is no next channel".into())
        }
        (
            DuplicateStep::NextMember { group },
            &ChannelBinding::FixtureChannel { fixture, channel },
        ) => {
            let f = playable(show, compiled, fixture)?;
            let (attribute, index) = channel_attribute(f, channel)
                .ok_or_else(|| format!("channel {} has no attribute", channel + 1))?;
            let all: Vec<_> = group_items(show, compiled, *group, attribute, index)?
                .faders
                .into_iter()
                .filter_map(|i| i.channel)
                .collect();
            let at = all
                .iter()
                .position(|b| *b == *binding)
                .ok_or("this fader is not on a member of the group")?;
            take(all, at, "members")
        }
        (DuplicateStep::NextMember { .. }, _) => {
            Err("only a fader on a channel of a fixture can go on to the next member".into())
        }
    }
}

/// The label of `copy`, a copy of `original` bound to something else: the
/// name of what it moves now when the label was just the name of what the
/// original moved, or nobody had chosen one.
pub(crate) fn relabel_copy(
    show: &Show,
    compiled: &CompiledShow,
    original: &Widget,
    copy: &mut Widget,
) {
    if matches!(copy.kind, WidgetKind::Slider { .. }) {
        let (before, now) = (moves(original), moves(copy));
        let label = &copy.props.label;
        if now != before && (is_plain(label) || names(show, compiled, before).contains(label)) {
            copy.props.label = names(show, compiled, now)
                .into_iter()
                .next()
                .unwrap_or_else(|| PLAIN_LABEL.into());
        }
    } else if original.function != copy.function {
        let old = original
            .function
            .and_then(|id| show.function(id))
            .map(|f| f.name.as_str());
        let new = copy.function.and_then(|id| show.function(id));
        let label = copy.props.label.as_str();
        if let Some(new) = new {
            if label.is_empty() || label == DEFAULT_BUTTON_LABEL || Some(label) == old {
                copy.props.label = new.name.clone();
            }
        }
    }
}

// ---------------------------------------------------------------- banks

/// What one fader of a new bank is bound to, and its name.
struct Item {
    channel: Option<ChannelBinding>,
    function: Option<FunctionId>,
    name: String,
}

/// What a binding gives the faders of a bank, in order.
struct Items {
    /// Name of the frame, when what the faders are bound to has one.
    title: Option<String>,
    faders: Vec<Item>,
}

/// An attribute as words ("ColorWheel": "Color Wheel").
fn attribute_name(attribute: Attribute) -> String {
    let mut out = String::new();
    for c in format!("{attribute:?}").chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

fn fixture_name(show: &Show, fixture: FixtureId) -> String {
    show.fixture(fixture)
        .map_or_else(|| fixture.0.to_string(), |f| f.name.clone())
}

fn channel_item(fixture: FixtureId, channel: u16, name: String) -> Item {
    Item {
        channel: Some(ChannelBinding::FixtureChannel { fixture, channel }),
        function: None,
        name,
    }
}

/// The channel of each member of a group that has it: the faders are named
/// after the lights, the frame after the channel.
fn group_items(
    show: &Show,
    compiled: &CompiledShow,
    group: GroupId,
    attribute: Attribute,
    index: u16,
) -> Result<Items, String> {
    let g = show
        .group(group)
        .ok_or_else(|| format!("there is no group {}", group.0))?;
    // (fixture, head, address in the mode, name of the channel)
    let mut found: Vec<(FixtureId, u16, u16, String)> = Vec::new();
    for m in &g.members {
        let Ok(f) = playable(show, compiled, m.fixture) else {
            continue;
        };
        let Some(slot) = head_slot(f, m.head, attribute, index) else {
            continue;
        };
        let Some(offset) = f.profile.slots.get(usize::from(slot)).map(|s| s.offset) else {
            continue;
        };
        // Heads may share a channel of the whole fixture.
        if !found
            .iter()
            .any(|(id, _, o, _)| (*id, *o) == (m.fixture, offset))
        {
            found.push((m.fixture, m.head, offset, channel_name(show, f, slot)));
        }
    }
    // The name the channels share, else the one of the attribute.
    let title = found
        .first()
        .map(|(.., name)| name)
        .filter(|first| !first.is_empty() && found.iter().all(|(.., name)| name == *first))
        .cloned()
        .unwrap_or_else(|| attribute_name(attribute));
    let faders = found
        .iter()
        .map(|&(fixture, head, offset, _)| {
            let mut name = fixture_name(show, fixture);
            if found.iter().filter(|(id, ..)| *id == fixture).count() > 1 {
                name = head_name(&name, u32::from(head));
            }
            channel_item(fixture, offset, name)
        })
        .collect();
    Ok(Items {
        title: Some(title),
        faders,
    })
}

/// Consecutive channels of a fixture: the faders are named after the
/// channels, the frame after the fixture.
fn fixture_items(
    show: &Show,
    compiled: &CompiledShow,
    fixture: FixtureId,
    first_channel: u16,
) -> Result<Items, String> {
    let channels = fixture_channels(show, compiled, fixture);
    // Also says why a fixture has none to give.
    playable(show, compiled, fixture)?;
    let faders = channels
        .iter()
        .filter(|c| c.channel >= first_channel)
        .map(|c| channel_item(fixture, c.channel, channel_label(&channels, c)))
        .collect();
    Ok(Items {
        title: Some(fixture_name(show, fixture)),
        faders,
    })
}

/// What a binding can give the faders of a bank (`None`: nothing in
/// particular, any number of faders).
fn bank_items(
    show: &Show,
    compiled: &CompiledShow,
    binding: &FaderBankBinding,
) -> Result<Option<Items>, String> {
    Ok(match binding {
        FaderBankBinding::None => None,
        &FaderBankBinding::Group {
            group,
            attribute,
            index,
        } => Some(group_items(show, compiled, group, attribute, index)?),
        &FaderBankBinding::Fixture {
            fixture,
            first_channel,
        } => Some(fixture_items(show, compiled, fixture, first_channel)?),
        FaderBankBinding::Functions { functions } => {
            let faders = functions
                .iter()
                .map(|&id| {
                    let f = show
                        .function(id)
                        .ok_or_else(|| format!("there is no function {}", id.0))?;
                    Ok(Item {
                        channel: None,
                        function: Some(id),
                        name: f.name.clone(),
                    })
                })
                .collect::<Result<_, String>>()?;
            Some(Items {
                title: None,
                faders,
            })
        }
    })
}

/// How many faders a bank with this binding can have (0: none).
pub fn bank_capacity(show: &Show, compiled: &CompiledShow, binding: &FaderBankBinding) -> u16 {
    match bank_items(show, compiled, binding) {
        Ok(None) => MAX_BANK_FADERS,
        Ok(Some(items)) => {
            u16::try_from(items.faders.len()).map_or(MAX_BANK_FADERS, |n| n.min(MAX_BANK_FADERS))
        }
        Err(_) => 0,
    }
}

/// Faders in a row of a bank, as on most controllers.
const PER_ROW: u16 = 8;
const GAP: u32 = 10;
/// Room for the title of the frame.
const HEADER: u32 = 24;
const BUTTON: (u32, u32) = (120, 40);
/// Narrowest frame with pages: room for its title next to the page buttons.
const PAGED_WIDTH: u32 = 240;
/// Smallest and largest side of a fader of a bank.
const FADER_SIDES: std::ops::RangeInclusive<u32> = 30..=1000;

/// A bank to create (see `Command::AddFaderBank`).
pub struct Bank<'a> {
    pub x: i32,
    pub y: i32,
    /// Page of the parent the bank goes on.
    pub page: u16,
    /// Pages of the bank itself.
    pub pages: u16,
    pub count: u16,
    pub width: u32,
    pub height: u32,
    pub mode: SliderMode,
    pub binding: &'a FaderBankBinding,
}

fn widget(id: u32, kind: WidgetKind, label: String, area: (u32, u32, u32, u32)) -> Widget {
    let (x, y, width, height) = area;
    Widget {
        id: WidgetId(id),
        kind,
        props: WidgetProps {
            x: i32::try_from(x).unwrap_or(i32::MAX),
            y: i32::try_from(y).unwrap_or(i32::MAX),
            width,
            height,
            label,
            ..WidgetProps::default()
        },
        function: None,
        children: Vec::new(),
    }
}

/// The page and the place on it of each of `count` faders spread over `pages`
/// pages in order, as evenly as they go (the first pages take one more).
fn spread(count: u16, pages: u16) -> impl Iterator<Item = (u16, u16)> {
    let (each, more) = (count / pages.max(1), count % pages.max(1));
    (0..pages)
        .flat_map(move |page| (0..each + u16::from(page < more)).map(move |place| (page, place)))
}

/// The frame of a new bank: its faders over its pages, in rows, and for
/// channel faders on every page the button that releases them. Ids are
/// `first_id` for the frame and the following ones for what is in it.
pub fn fader_bank(
    show: &Show,
    compiled: &CompiledShow,
    bank: &Bank<'_>,
    first_id: u32,
) -> Result<Widget, String> {
    if bank.count == 0 || bank.count > MAX_BANK_FADERS {
        return Err(format!("a bank has 1 to {MAX_BANK_FADERS} faders"));
    }
    if bank.pages == 0 || bank.pages > bank.count {
        return Err(format!(
            "{} faders go on 1 to {} pages",
            bank.count, bank.count
        ));
    }
    if !FADER_SIDES.contains(&bank.width) || !FADER_SIDES.contains(&bank.height) {
        return Err(format!(
            "a fader is {} to {} wide and high",
            FADER_SIDES.start(),
            FADER_SIDES.end()
        ));
    }
    let channels = bank.mode == SliderMode::Channel;
    match bank.binding {
        FaderBankBinding::Group { .. } | FaderBankBinding::Fixture { .. } if !channels => {
            return Err("only channel faders can be bound to channels".into());
        }
        FaderBankBinding::Functions { .. }
            if !matches!(bank.mode, SliderMode::Playback | SliderMode::Submaster) =>
        {
            return Err("only playback and submaster faders take functions".into());
        }
        _ => {}
    }
    let items = bank_items(show, compiled, bank.binding)?;
    if let Some(items) = &items {
        if items.faders.len() < usize::from(bank.count) {
            return Err(format!(
                "{} faders asked, but there is something for {} only",
                bank.count,
                items.faders.len()
            ));
        }
    }
    let mut next_id = first_id;
    let mut id = || {
        next_id = next_id.saturating_add(1);
        next_id
    };
    let mut children: Vec<Widget> = spread(bank.count, bank.pages)
        .zip(0..bank.count)
        .map(|((page, place), i)| {
            let item = items.as_ref().and_then(|b| b.faders.get(usize::from(i)));
            let name = item
                .map(|item| item.name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| format!("Fader {}", i + 1));
            let at = (
                GAP + u32::from(place % PER_ROW) * (bank.width + GAP),
                HEADER + u32::from(place / PER_ROW) * (bank.height + GAP),
            );
            let mut w = widget(
                id(),
                WidgetKind::Slider { mode: bank.mode },
                name,
                (at.0, at.1, bank.width, bank.height),
            );
            w.props.page = page;
            if let Some(item) = item {
                w.props.channel = item.channel;
                w.function = item.function;
            }
            w
        })
        .collect();
    // The fullest page sets the size of the frame.
    let most = bank.count.div_ceil(bank.pages);
    let mut width = GAP + u32::from(most.min(PER_ROW)) * (bank.width + GAP);
    let mut height = HEADER + u32::from(most.div_ceil(PER_ROW)) * (bank.height + GAP);
    if bank.pages > 1 {
        width = width.max(PAGED_WIDTH);
    }
    if channels {
        width = width.max(BUTTON.0 + 2 * GAP);
        for page in 0..bank.pages {
            let mut button = widget(
                id(),
                WidgetKind::Button {
                    action: ButtonAction::ReleaseBank,
                },
                "Release bank".into(),
                (GAP, height, BUTTON.0, BUTTON.1),
            );
            button.props.page = page;
            children.push(button);
        }
        height += BUTTON.1 + GAP;
    }
    let title = items
        .and_then(|items| items.title)
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| "Fader bank".into());
    let mut frame = widget(
        first_id,
        WidgetKind::Frame {
            pages: bank.pages,
            circular: false,
            page_names: Vec::new(),
        },
        title,
        (0, 0, width, height),
    );
    frame.props.x = bank.x;
    frame.props.y = bank.y;
    frame.props.page = bank.page;
    frame.children = children;
    Ok(frame)
}
