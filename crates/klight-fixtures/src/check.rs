//! Checks of a fixture definition, run by the editor before a save and by the
//! engine when it loads a user file (SPEC §7.3). Errors refuse the definition;
//! warnings allow it.

use klight_model::{
    Attribute, CapabilityKind, ChannelByte, DefinitionIssue, FixtureDefinition, IssueSeverity,
    ModeDef, Physical, UNIVERSE_SIZE,
};

fn error(field: impl Into<String>, message: impl Into<String>) -> DefinitionIssue {
    DefinitionIssue {
        severity: IssueSeverity::Error,
        field: field.into(),
        message: message.into(),
    }
}

fn warning(field: impl Into<String>, message: impl Into<String>) -> DefinitionIssue {
    DefinitionIssue {
        severity: IssueSeverity::Warning,
        field: field.into(),
        message: message.into(),
    }
}

/// Whether `issues` holds an error (the definition must be refused).
pub fn has_errors(issues: &[DefinitionIssue]) -> bool {
    issues.iter().any(|i| i.severity == IssueSeverity::Error)
}

/// Checks a definition. Never panics, whatever the input.
pub fn check_definition(def: &FixtureDefinition) -> Vec<DefinitionIssue> {
    let mut out = Vec::new();
    if def.manufacturer.trim().is_empty() {
        out.push(error("manufacturer", "the manufacturer is empty"));
    }
    if def.model.trim().is_empty() {
        out.push(error("model", "the model is empty"));
    }
    if def.channels.is_empty() {
        out.push(error("channels", "the definition has no channels"));
    }
    if def.modes.is_empty() {
        out.push(error("modes", "the definition has no modes"));
    }
    check_channels(def, &mut out);
    for (i, mode) in def.modes.iter().enumerate() {
        check_mode(def, i, mode, &mut out);
    }
    check_physical(def, &mut out);
    out
}

fn check_channels(def: &FixtureDefinition, out: &mut Vec<DefinitionIssue>) {
    for (i, ch) in def.channels.iter().enumerate() {
        let name = ch.name.trim();
        if name.is_empty() {
            out.push(error(
                format!("channels[{i}].name"),
                "the channel has no name",
            ));
        } else if def.channels.iter().take(i).any(|o| o.name.trim() == name) {
            out.push(error(
                format!("channels[{i}].name"),
                format!("another channel is already named '{name}'"),
            ));
        }
        check_capabilities(i, ch, out);
    }
}

fn check_capabilities(
    channel: usize,
    ch: &klight_model::ChannelDef,
    out: &mut Vec<DefinitionIssue>,
) {
    let mut valid: Vec<(u8, u8, usize)> = Vec::new();
    for (j, cap) in ch.capabilities.iter().enumerate() {
        let field = format!("channels[{channel}].capabilities[{j}]");
        if cap.min > cap.max {
            out.push(error(
                field.clone(),
                format!("the range starts at {} and ends at {}", cap.min, cap.max),
            ));
        } else {
            valid.push((cap.min, cap.max, j));
        }
        match &cap.kind {
            CapabilityKind::Strobe { hz_min, hz_max } if hz_min.is_none() || hz_max.is_none() => {
                out.push(warning(
                    field.clone(),
                    "the strobe range does not say its frequency in Hz",
                ));
            }
            CapabilityKind::Generic | CapabilityKind::Gobo | CapabilityKind::Open
                if ch.attribute == Attribute::ColorWheel && !is_motion_name(&cap.name) =>
            {
                out.push(warning(field, "the color wheel slot has no color"));
            }
            CapabilityKind::Dimmer { .. }
                if !matches!(ch.attribute, Attribute::Shutter | Attribute::Dimmer) =>
            {
                out.push(warning(
                    field,
                    "a dimmer range is used only on a shutter or dimmer channel",
                ));
            }
            _ => {}
        }
    }
    valid.sort_unstable();
    let mut overlapped = false;
    for pair in valid.windows(2) {
        if let [a, b] = pair {
            if b.0 <= a.1 {
                overlapped = true;
                out.push(error(
                    format!("channels[{channel}].capabilities[{}]", b.2),
                    format!(
                        "the range {}-{} overlaps the range {}-{}",
                        b.0, b.1, a.0, a.1
                    ),
                ));
            }
        }
    }
    if !ch.capabilities.is_empty() && !overlapped {
        let mut covered = [false; 256];
        for (lo, hi, _) in &valid {
            for v in *lo..=*hi {
                if let Some(c) = covered.get_mut(usize::from(v)) {
                    *c = true;
                }
            }
        }
        if let Some(first) = covered.iter().position(|c| !*c) {
            out.push(warning(
                format!("channels[{channel}].capabilities"),
                format!("no capability covers the value {first} (and possibly others)"),
            ));
        }
    }
}

/// Wheel ranges that turn the wheel instead of selecting a color.
fn is_motion_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "rot", "spin", "rainbow", "scroll", "cycle", "random", "speed",
    ]
    .iter()
    .any(|w| n.contains(w))
}

fn check_mode(
    def: &FixtureDefinition,
    index: usize,
    mode: &ModeDef,
    out: &mut Vec<DefinitionIssue>,
) {
    let base = format!("modes[{index}]");
    let name = mode.name.trim();
    if name.is_empty() {
        out.push(error(format!("{base}.name"), "the mode has no name"));
    } else if def.modes.iter().take(index).any(|o| o.name.trim() == name) {
        out.push(error(
            format!("{base}.name"),
            format!("another mode is already named '{name}'"),
        ));
    }
    if mode.channels.is_empty() {
        out.push(error(
            format!("{base}.channels"),
            "the mode has no channels",
        ));
    }
    if mode.channels.len() > UNIVERSE_SIZE {
        out.push(error(
            format!("{base}.channels"),
            format!(
                "the mode has {} channels, a universe holds {UNIVERSE_SIZE}",
                mode.channels.len()
            ),
        ));
    }
    let mut seen: Vec<u16> = Vec::new();
    let mut in_range: Vec<&klight_model::ChannelDef> = Vec::new();
    for (pos, &idx) in mode.channels.iter().enumerate() {
        let field = format!("{base}.channels[{pos}]");
        match def.channels.get(usize::from(idx)) {
            None => out.push(error(field, format!("channel {idx} does not exist"))),
            Some(ch) => {
                if seen.contains(&idx) {
                    out.push(error(
                        field,
                        format!("the channel '{}' is already in the mode", ch.name),
                    ));
                } else {
                    seen.push(idx);
                }
                in_range.push(ch);
            }
        }
    }
    for (pos, &idx) in mode.channels.iter().enumerate() {
        let Some(ch) = def.channels.get(usize::from(idx)) else {
            continue;
        };
        if ch.byte == ChannelByte::Fine
            && !in_range
                .iter()
                .any(|c| c.byte == ChannelByte::Coarse && c.attribute == ch.attribute)
        {
            out.push(error(
                format!("{base}.channels[{pos}]"),
                format!(
                    "the fine channel '{}' has no coarse channel of the same attribute in the mode",
                    ch.name
                ),
            ));
        }
    }
    check_heads(def, &base, mode, out);
    if let Some(p) = &mode.physical {
        check_pan_tilt(def, Some(mode), p, &format!("{base}.physical"), out);
    }
}

fn check_heads(
    def: &FixtureDefinition,
    base: &str,
    mode: &ModeDef,
    out: &mut Vec<DefinitionIssue>,
) {
    let mut in_a_head = vec![false; mode.channels.len()];
    for (h, head) in mode.heads.iter().enumerate() {
        for (k, &pos) in head.channels.iter().enumerate() {
            match in_a_head.get_mut(usize::from(pos)) {
                Some(slot) => *slot = true,
                None => out.push(error(
                    format!("{base}.heads[{h}].channels[{k}]"),
                    format!(
                        "position {pos} is outside the mode ({} channels)",
                        mode.channels.len()
                    ),
                )),
            }
        }
    }
    if mode.heads.len() > 1 {
        let uncovered = mode.channels.iter().enumerate().any(|(pos, &idx)| {
            let colour = def.channels.get(usize::from(idx)).is_some_and(|c| {
                c.attribute.is_additive_color() || c.attribute.is_subtractive_color()
            });
            colour && !in_a_head.get(pos).copied().unwrap_or(false)
        });
        if uncovered {
            out.push(warning(
                format!("{base}.heads"),
                "some color channels of the mode belong to no head",
            ));
        }
    }
}

fn check_physical(def: &FixtureDefinition, out: &mut Vec<DefinitionIssue>) {
    check_pan_tilt(def, None, &def.physical, "physical", out);
}

/// Pan/tilt channels need a range in degrees for pointing and the 3D view.
fn check_pan_tilt(
    def: &FixtureDefinition,
    only: Option<&ModeDef>,
    physical: &Physical,
    field: &str,
    out: &mut Vec<DefinitionIssue>,
) {
    let uses = |attr: Attribute| {
        let in_mode = |m: &ModeDef| {
            m.channels.iter().any(|&i| {
                def.channels
                    .get(usize::from(i))
                    .is_some_and(|c| c.attribute == attr)
            })
        };
        match only {
            Some(m) => in_mode(m),
            None => def.modes.iter().any(in_mode),
        }
    };
    for (attr, value, name) in [
        (Attribute::Pan, physical.pan_max_deg, "pan_max_deg"),
        (Attribute::Tilt, physical.tilt_max_deg, "tilt_max_deg"),
    ] {
        if uses(attr) && (value.is_nan() || value <= 0.0) {
            out.push(warning(
                format!("{field}.{name}"),
                "needed for pointing and the 3D view: the range in degrees is 0",
            ));
        }
    }
}
