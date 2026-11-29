//! Channel faders: their bindings resolved to DMX addresses, and the fader
//! banks. Pure functions of the show, used by the engine and, through the wasm
//! crate, by the UI.

use klight_model::inspect::{ChannelChoice, FixtureChannelChoice};
use klight_model::vc::{
    ButtonAction, ChannelBinding, FaderBankBinding, SliderMode, Widget, WidgetKind, WidgetProps,
    MAX_BANK_FADERS,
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
    /// What the first target is (`None`: a raw address nothing is patched on).
    pub underneath: Option<Underneath>,
    pub release_fade: TimeValue,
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
        if !w.is_channel_fader() {
            return;
        }
        let resolution = match &w.props.channel {
            None => Resolution::default(),
            Some(binding) => resolve(show, compiled, binding).unwrap_or_else(|e| {
                warnings.push(format!("console fader {}: {e}", w.id.0));
                Resolution::default()
            }),
        };
        if !resolution.left_out.is_empty() {
            warnings.push(format!(
                "console fader {}: without that channel: {}",
                w.id.0,
                resolution.left_out.join(", ")
            ));
        }
        faders.push(CompiledFader {
            widget: w.id,
            targets: resolution.targets,
            underneath: resolution.underneath,
            release_fade: w.props.release_fade,
        });
    });
    compiled.faders = faders;
    for w in warnings {
        compiled.warn(w);
    }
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

// ---------------------------------------------------------------- banks

/// What one fader of a new bank is bound to.
type Bound = (Option<ChannelBinding>, Option<FunctionId>);

/// What a binding can give the faders of a bank, in order (`None`: nothing in
/// particular, any number of faders).
fn bank_items(
    show: &Show,
    compiled: &CompiledShow,
    binding: &FaderBankBinding,
) -> Result<Option<Vec<Bound>>, String> {
    let channel = |fixture, channel| {
        (
            Some(ChannelBinding::FixtureChannel { fixture, channel }),
            None,
        )
    };
    Ok(match binding {
        FaderBankBinding::None => None,
        &FaderBankBinding::Group {
            group,
            attribute,
            index,
        } => {
            let g = show
                .group(group)
                .ok_or_else(|| format!("there is no group {}", group.0))?;
            let mut items: Vec<Bound> = Vec::new();
            for m in &g.members {
                let Ok(f) = playable(show, compiled, m.fixture) else {
                    continue;
                };
                let offset = head_slot(f, m.head, attribute, index)
                    .and_then(|s| f.profile.slots.get(usize::from(s)))
                    .map(|s| s.offset);
                if let Some(offset) = offset {
                    let item = channel(m.fixture, offset);
                    if !items.contains(&item) {
                        items.push(item);
                    }
                }
            }
            Some(items)
        }
        &FaderBankBinding::Fixture {
            fixture,
            first_channel,
        } => {
            let f = playable(show, compiled, fixture)?;
            Some(
                f.profile
                    .slots
                    .iter()
                    .filter(|s| s.offset >= first_channel)
                    .map(|s| channel(fixture, s.offset))
                    .collect(),
            )
        }
        FaderBankBinding::Functions { functions } => {
            if let Some(missing) = functions.iter().find(|&&f| show.function(f).is_none()) {
                return Err(format!("there is no function {}", missing.0));
            }
            Some(functions.iter().map(|&f| (None, Some(f))).collect())
        }
    })
}

/// How many faders a bank with this binding can have (0: none).
pub fn bank_capacity(show: &Show, compiled: &CompiledShow, binding: &FaderBankBinding) -> u16 {
    match bank_items(show, compiled, binding) {
        Ok(None) => MAX_BANK_FADERS,
        Ok(Some(items)) => {
            u16::try_from(items.len()).map_or(MAX_BANK_FADERS, |n| n.min(MAX_BANK_FADERS))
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
/// Smallest and largest side of a fader of a bank.
const FADER_SIDES: std::ops::RangeInclusive<u32> = 30..=1000;

/// A bank to create (see `Command::AddFaderBank`).
pub struct Bank<'a> {
    pub x: i32,
    pub y: i32,
    pub page: u16,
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

/// The frame of a new bank: its faders in rows, numbered from 1, and for
/// channel faders the button that releases them. Ids are `first_id` for the
/// frame and the following ones for what is in it.
pub fn fader_bank(
    show: &Show,
    compiled: &CompiledShow,
    bank: &Bank<'_>,
    first_id: u32,
) -> Result<Widget, String> {
    if bank.count == 0 || bank.count > MAX_BANK_FADERS {
        return Err(format!("a bank has 1 to {MAX_BANK_FADERS} faders"));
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
        if items.len() < usize::from(bank.count) {
            return Err(format!(
                "{} faders asked, but there is something for {} only",
                bank.count,
                items.len()
            ));
        }
    }
    let columns = bank.count.min(PER_ROW);
    let rows = bank.count.div_ceil(PER_ROW);
    let at = |i: u16| {
        (
            GAP + u32::from(i % PER_ROW) * (bank.width + GAP),
            HEADER + u32::from(i / PER_ROW) * (bank.height + GAP),
        )
    };
    let mut children: Vec<Widget> = (0..bank.count)
        .map(|i| {
            let (x, y) = at(i);
            let mut w = widget(
                first_id.saturating_add(1 + u32::from(i)),
                WidgetKind::Slider { mode: bank.mode },
                format!("Fader {}", i + 1),
                (x, y, bank.width, bank.height),
            );
            if let Some((channel, function)) = items.as_ref().and_then(|b| b.get(usize::from(i))) {
                w.props.channel = *channel;
                w.function = *function;
            }
            w
        })
        .collect();
    let mut width = GAP + u32::from(columns) * (bank.width + GAP);
    let mut height = HEADER + u32::from(rows) * (bank.height + GAP);
    if channels {
        width = width.max(BUTTON.0 + 2 * GAP);
        children.push(widget(
            first_id.saturating_add(1 + u32::from(bank.count)),
            WidgetKind::Button {
                action: ButtonAction::ReleaseBank,
            },
            "Release bank".into(),
            (GAP, height, BUTTON.0, BUTTON.1),
        ));
        height += BUTTON.1 + GAP;
    }
    let mut frame = widget(
        first_id,
        WidgetKind::Frame {
            pages: 1,
            circular: false,
            page_names: Vec::new(),
        },
        "Fader bank".into(),
        (0, 0, width, height),
    );
    frame.props.x = bank.x;
    frame.props.y = bank.y;
    frame.props.page = bank.page;
    frame.children = children;
    Ok(frame)
}
