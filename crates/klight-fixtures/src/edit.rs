//! Pure helpers of the fixture editor (SPEC §7.3): the UI calls these through
//! `klight-wasm` instead of re-implementing them.

use klight_model::fixture_def::ServiceAction;
use klight_model::{
    Attribute, Capability, CapabilityKind, CapabilityPreset, ChannelByte, ChannelDef,
    FixtureDefinition, HeadDef, ModeDef, Rgb8, UNIVERSE_SIZE,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("channel {0} does not exist")]
    NoChannel(u16),
    #[error("mode {0} does not exist")]
    NoMode(usize),
    #[error("the channel is already a fine channel")]
    AlreadyFine,
    #[error("the definition would have too many channels")]
    TooManyChannels,
    #[error("the mode would have more than {UNIVERSE_SIZE} channels")]
    ModeTooLong,
    #[error("at least one channel and one copy are needed")]
    Empty,
    #[error("position {0} is outside the mode")]
    NoPosition(usize),
}

fn next_index(def: &FixtureDefinition) -> Result<u16, EditError> {
    u16::try_from(def.channels.len()).map_err(|_| EditError::TooManyChannels)
}

/// Adds the fine channel of `channel` (same attribute, byte `Fine`, no
/// capabilities) and returns its index. With `mode`, the new channel goes
/// right after the coarse one in that mode and the heads are shifted to match.
pub fn add_fine_channel(
    def: &mut FixtureDefinition,
    channel: u16,
    mode: Option<usize>,
) -> Result<u16, EditError> {
    let coarse = def
        .channels
        .get(usize::from(channel))
        .ok_or(EditError::NoChannel(channel))?;
    if coarse.byte == ChannelByte::Fine {
        return Err(EditError::AlreadyFine);
    }
    let fine = ChannelDef {
        name: format!("{} Fine", coarse.name.trim()),
        attribute: coarse.attribute,
        byte: ChannelByte::Fine,
        default: 0,
        capabilities: Vec::new(),
    };
    let new_index = next_index(def)?;
    if let Some(m) = mode {
        let mode_def = def.modes.get(m).ok_or(EditError::NoMode(m))?;
        if mode_def.channels.len() >= UNIVERSE_SIZE {
            return Err(EditError::ModeTooLong);
        }
    }
    def.channels.push(fine);
    if let Some(m) = mode {
        if let Some(mode_def) = def.modes.get_mut(m) {
            if let Some(pos) = mode_def.channels.iter().position(|&c| c == channel) {
                let at = pos.saturating_add(1);
                mode_def.channels.insert(at, new_index);
                let at = u16::try_from(at).unwrap_or(u16::MAX);
                let mut owner: Option<usize> = None;
                for (h, head) in mode_def.heads.iter_mut().enumerate() {
                    for p in &mut head.channels {
                        if *p >= at {
                            *p = p.saturating_add(1);
                        }
                    }
                    if head.channels.contains(&at.saturating_sub(1)) {
                        owner = Some(h);
                    }
                }
                if let Some(head) = owner.and_then(|h| mode_def.heads.get_mut(h)) {
                    head.channels.push(at);
                }
            } else {
                mode_def.channels.push(new_index);
            }
        }
    }
    Ok(new_index)
}

/// Repeats a group of channels `copies` times as heads (pixel bars): the
/// channels are copied with a numeric suffix, appended to `mode` and each copy
/// becomes a head. Existing heads are kept.
pub fn repeat_channels_as_heads(
    def: &mut FixtureDefinition,
    mode: usize,
    group: &[u16],
    copies: u16,
) -> Result<(), EditError> {
    if group.is_empty() || copies == 0 {
        return Err(EditError::Empty);
    }
    let mut templates = Vec::with_capacity(group.len());
    for &c in group {
        templates.push(
            def.channels
                .get(usize::from(c))
                .cloned()
                .ok_or(EditError::NoChannel(c))?,
        );
    }
    let current = def
        .modes
        .get(mode)
        .ok_or(EditError::NoMode(mode))?
        .channels
        .len();
    let added = group.len().saturating_mul(usize::from(copies));
    if current.saturating_add(added) > UNIVERSE_SIZE {
        return Err(EditError::ModeTooLong);
    }
    if def.channels.len().saturating_add(added) > usize::from(u16::MAX) {
        return Err(EditError::TooManyChannels);
    }
    let mut new_channels = Vec::new();
    let mut new_heads = Vec::new();
    let mut position = u16::try_from(current).map_err(|_| EditError::ModeTooLong)?;
    let mut index = next_index(def)?;
    for k in 1..=copies {
        let mut head = HeadDef::default();
        for t in &templates {
            let mut ch = t.clone();
            ch.name = format!("{} {k}", t.name.trim());
            def.channels.push(ch);
            new_channels.push(index);
            head.channels.push(position);
            index = index.saturating_add(1);
            position = position.saturating_add(1);
        }
        new_heads.push(head);
    }
    if let Some(m) = def.modes.get_mut(mode) {
        m.channels.extend(new_channels);
        m.heads.extend(new_heads);
    }
    Ok(())
}

/// Drops position `pos` of a mode and moves the head positions after it.
fn remove_position(mode: &mut ModeDef, pos: usize) {
    if pos >= mode.channels.len() {
        return;
    }
    mode.channels.remove(pos);
    let pos = u16::try_from(pos).unwrap_or(u16::MAX);
    for head in &mut mode.heads {
        head.channels.retain(|p| *p != pos);
        for p in &mut head.channels {
            if *p > pos {
                *p -= 1;
            }
        }
    }
}

/// Removes a channel from the definition, from every mode (heads follow) and
/// renumbers the channels after it.
pub fn remove_channel(def: &mut FixtureDefinition, channel: u16) -> Result<(), EditError> {
    if usize::from(channel) >= def.channels.len() {
        return Err(EditError::NoChannel(channel));
    }
    def.channels.remove(usize::from(channel));
    for mode in &mut def.modes {
        while let Some(pos) = mode.channels.iter().position(|&c| c == channel) {
            remove_position(mode, pos);
        }
        for c in &mut mode.channels {
            if *c > channel {
                *c -= 1;
            }
        }
    }
    Ok(())
}

/// Takes the channel at position `pos` out of a mode (the channel stays in the
/// definition).
pub fn remove_mode_channel(
    def: &mut FixtureDefinition,
    mode: usize,
    pos: usize,
) -> Result<(), EditError> {
    let m = def.modes.get_mut(mode).ok_or(EditError::NoMode(mode))?;
    if pos >= m.channels.len() {
        return Err(EditError::NoPosition(pos));
    }
    remove_position(m, pos);
    Ok(())
}

/// Moves the channel at position `from` to position `to` in a mode; the heads
/// keep pointing at the same channels.
pub fn move_mode_channel(
    def: &mut FixtureDefinition,
    mode: usize,
    from: usize,
    to: usize,
) -> Result<(), EditError> {
    let m = def.modes.get_mut(mode).ok_or(EditError::NoMode(mode))?;
    let len = m.channels.len();
    if from >= len {
        return Err(EditError::NoPosition(from));
    }
    if to >= len {
        return Err(EditError::NoPosition(to));
    }
    // order[new position] = old position
    let mut order: Vec<usize> = (0..len).collect();
    let moved = order.remove(from);
    order.insert(to, moved);
    m.channels = order
        .iter()
        .filter_map(|&old| m.channels.get(old).copied())
        .collect();
    for head in &mut m.heads {
        for p in &mut head.channels {
            if let Some(new) = order.iter().position(|&old| old == usize::from(*p)) {
                *p = u16::try_from(new).unwrap_or(u16::MAX);
            }
        }
    }
    Ok(())
}

fn range(min: u8, max: u8, name: &str, kind: CapabilityKind) -> Capability {
    Capability {
        min,
        max,
        name: name.to_owned(),
        kind,
    }
}

fn preset(id: &str, label: &str, capabilities: Vec<Capability>) -> CapabilityPreset {
    CapabilityPreset {
        id: id.to_owned(),
        label: label.to_owned(),
        capabilities,
    }
}

/// Splits 0-255 into `n` consecutive ranges (the last one takes the rest).
fn slots(n: u8) -> Vec<(u8, u8)> {
    let n = u16::from(n.max(1));
    let width = 256 / n;
    (0..n)
        .map(|i| {
            let lo = i * width;
            let hi = if i + 1 == n { 255 } else { lo + width - 1 };
            (
                u8::try_from(lo).unwrap_or(u8::MAX),
                u8::try_from(hi).unwrap_or(u8::MAX),
            )
        })
        .collect()
}

/// Capability presets of an attribute (empty when it has none).
pub fn capability_presets(attribute: Attribute) -> Vec<CapabilityPreset> {
    let strobe = |lo, hi| {
        range(
            lo,
            hi,
            "Strobe slow to fast",
            CapabilityKind::Strobe {
                hz_min: Some(1.0),
                hz_max: Some(20.0),
            },
        )
    };
    match attribute {
        Attribute::Shutter => vec![
            preset(
                "shutter-closed-open-strobe",
                "Closed, open, strobe slow to fast",
                vec![
                    range(0, 9, "Closed", CapabilityKind::ShutterClosed),
                    range(10, 19, "Open", CapabilityKind::ShutterOpen),
                    strobe(20, 255),
                ],
            ),
            preset(
                "shutter-closed-dimmer-strobe-open",
                "Closed, dimmer, strobe slow to fast, open",
                vec![
                    range(0, 4, "Closed", CapabilityKind::ShutterClosed),
                    range(
                        5,
                        131,
                        "Dimmer 0-100%",
                        CapabilityKind::Dimmer { reversed: false },
                    ),
                    strobe(132, 252),
                    range(253, 255, "Open", CapabilityKind::ShutterOpen),
                ],
            ),
            preset(
                "shutter-open-strobe",
                "Open, strobe slow to fast",
                vec![
                    range(0, 9, "Open", CapabilityKind::ShutterOpen),
                    strobe(10, 255),
                ],
            ),
        ],
        Attribute::ColorWheel => {
            let colors = [
                ("White", Rgb8::new(255, 255, 255)),
                ("Red", Rgb8::new(255, 0, 0)),
                ("Orange", Rgb8::new(255, 128, 0)),
                ("Yellow", Rgb8::new(255, 255, 0)),
                ("Green", Rgb8::new(0, 255, 0)),
                ("Blue", Rgb8::new(0, 0, 255)),
            ];
            let caps = slots(6)
                .into_iter()
                .zip(colors)
                .map(|((lo, hi), (name, color))| {
                    range(
                        lo,
                        hi,
                        name,
                        CapabilityKind::Color {
                            color,
                            color2: None,
                        },
                    )
                })
                .collect();
            vec![preset("color-wheel-basic", "White and five colors", caps)]
        }
        Attribute::Gobo => {
            let mut caps = vec![range(0, 15, "Open", CapabilityKind::Open)];
            // Six gobos share 16-255 (40 values each).
            for i in 0..6u8 {
                let lo = 16 + i * 40;
                let hi = if i == 5 { 255 } else { lo + 39 };
                caps.push(range(
                    lo,
                    hi,
                    &format!("Gobo {}", i + 1),
                    CapabilityKind::Gobo,
                ));
            }
            vec![preset("gobo-open-and-six", "Open and six gobos", caps)]
        }
        Attribute::Prism => vec![preset(
            "prism-off-on",
            "Open, prism",
            vec![
                range(0, 127, "Open", CapabilityKind::Open),
                range(128, 255, "Prism", CapabilityKind::PrismOn),
            ],
        )],
        Attribute::Maintenance => vec![preset(
            "maintenance-reset-lamp",
            "Reset, lamp on, lamp off",
            vec![
                range(0, 9, "No function", CapabilityKind::Generic),
                range(
                    10,
                    19,
                    "Reset",
                    CapabilityKind::Service {
                        action: ServiceAction::Reset,
                    },
                ),
                range(
                    20,
                    29,
                    "Lamp on",
                    CapabilityKind::Service {
                        action: ServiceAction::LampOn,
                    },
                ),
                range(
                    30,
                    39,
                    "Lamp off",
                    CapabilityKind::Service {
                        action: ServiceAction::LampOff,
                    },
                ),
                range(40, 255, "No function", CapabilityKind::Generic),
            ],
        )],
        _ => Vec::new(),
    }
}
