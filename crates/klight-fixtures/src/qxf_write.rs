//! QLC+ `.qxf` writer, for exporting a definition made in KLight so it can be
//! contributed to QLC+. `parse_qxf(write_qxf(d))` gives `d` back for every
//! definition the parser produces (tested over the whole QLC+ library); what a
//! `.qxf` cannot say (the `Open` capability outside gobo and prism wheels, a
//! service action of kind `Other`) is written as the nearest thing.

use std::fmt::Write as _;

use klight_model::fixture_def::ServiceAction;

use crate::shutter_dimmer::dimmer_range_name;
use klight_model::{
    Attribute, Capability, CapabilityKind, ChannelByte, ChannelDef, FixtureDefinition, FixtureKind,
    ModeDef, Physical,
};

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Control characters are not valid in XML 1.0.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

fn kind_name(kind: FixtureKind) -> &'static str {
    match kind {
        FixtureKind::Dimmer => "Dimmer",
        FixtureKind::ColorChanger => "Color Changer",
        FixtureKind::MovingHead => "Moving Head",
        FixtureKind::Scanner => "Scanner",
        FixtureKind::Flower => "Flower",
        FixtureKind::Effect => "Effect",
        FixtureKind::Strobe => "Strobe",
        FixtureKind::Smoke => "Smoke",
        FixtureKind::Hazer => "Hazer",
        FixtureKind::Fan => "Fan",
        FixtureKind::Laser => "Laser",
        FixtureKind::LedBarBeams => "LED Bar (Beams)",
        FixtureKind::LedBarPixels => "LED Bar (Pixels)",
        FixtureKind::Other => "Other",
    }
}

/// QLC+ channel preset of an attribute, when there is one that reads back as
/// the same attribute.
fn preset(attribute: Attribute) -> Option<&'static str> {
    Some(match attribute {
        Attribute::Dimmer => "IntensityMasterDimmer",
        Attribute::Red => "IntensityRed",
        Attribute::Green => "IntensityGreen",
        Attribute::Blue => "IntensityBlue",
        Attribute::White => "IntensityWhite",
        Attribute::Amber => "IntensityAmber",
        Attribute::Uv => "IntensityUV",
        Attribute::Lime => "IntensityLime",
        Attribute::Indigo => "IntensityIndigo",
        Attribute::Cyan => "IntensityCyan",
        Attribute::Magenta => "IntensityMagenta",
        Attribute::Yellow => "IntensityYellow",
        Attribute::ColorTemperature => "ColorCTOMixer",
        Attribute::Pan => "PositionPan",
        Attribute::Tilt => "PositionTilt",
        Attribute::ColorWheel => "ColorWheel",
        Attribute::Gobo => "GoboWheel",
        Attribute::PrismRotation => "PrismRotationSlowFast",
        Attribute::Shutter => "ShutterStrobeSlowFast",
        Attribute::Zoom => "BeamZoomSmallBig",
        Attribute::Focus => "BeamFocusNearFar",
        Attribute::Iris => "ShutterIrisMinToMax",
        Attribute::Speed => "SpeedPanTiltSlowFast",
        Attribute::NoFunction => "NoFunction",
        _ => return None,
    })
}

/// Group (and colour) of an attribute, for channels written without preset.
fn group(attribute: Attribute) -> (&'static str, Option<&'static str>) {
    match attribute {
        Attribute::Dimmer => ("Intensity", None),
        Attribute::Red => ("Intensity", Some("Red")),
        Attribute::Green => ("Intensity", Some("Green")),
        Attribute::Blue => ("Intensity", Some("Blue")),
        Attribute::White => ("Intensity", Some("White")),
        Attribute::Amber => ("Intensity", Some("Amber")),
        Attribute::Uv => ("Intensity", Some("UV")),
        Attribute::Lime => ("Intensity", Some("Lime")),
        Attribute::Indigo => ("Intensity", Some("Indigo")),
        Attribute::Cyan => ("Intensity", Some("Cyan")),
        Attribute::Magenta => ("Intensity", Some("Magenta")),
        Attribute::Yellow => ("Intensity", Some("Yellow")),
        Attribute::Pan => ("Pan", None),
        Attribute::Tilt => ("Tilt", None),
        Attribute::ColorWheel | Attribute::ColorTemperature => ("Colour", None),
        Attribute::Gobo | Attribute::GoboRotation => ("Gobo", None),
        Attribute::Prism | Attribute::PrismRotation => ("Prism", None),
        Attribute::Shutter | Attribute::Iris => ("Shutter", None),
        Attribute::Zoom | Attribute::Focus | Attribute::Frost | Attribute::Other => ("Beam", None),
        Attribute::Speed => ("Speed", None),
        Attribute::Effect => ("Effect", None),
        Attribute::Maintenance => ("Maintenance", None),
        Attribute::NoFunction => ("Nothing", None),
    }
}

fn write_channel(out: &mut String, ch: &ChannelDef) {
    let fine = ch.byte == ChannelByte::Fine;
    let _ = write!(out, " <Channel Name=\"{}\"", esc(&ch.name));
    let use_preset = match (ch.attribute, fine) {
        // QLC+ names the fine byte of a gobo wheel "GoboIndexFine".
        (Attribute::Gobo, true) => Some("GoboIndex"),
        (a, _) => preset(a),
    };
    if let Some(p) = use_preset {
        let _ = write!(out, " Preset=\"{p}{}\"", if fine { "Fine" } else { "" });
    }
    if ch.default != 0 {
        let _ = write!(out, " Default=\"{}\"", ch.default);
    }
    let needs_group = use_preset.is_none();
    if !needs_group && ch.capabilities.is_empty() {
        out.push_str("/>\n");
        return;
    }
    out.push_str(">\n");
    if needs_group {
        let (g, colour) = group(ch.attribute);
        let _ = writeln!(out, "  <Group Byte=\"{}\">{g}</Group>", u8::from(fine));
        if let Some(c) = colour {
            let _ = writeln!(out, "  <Colour>{c}</Colour>");
        }
    }
    for cap in &ch.capabilities {
        write_capability(out, cap);
    }
    out.push_str(" </Channel>\n");
}

fn hex(c: klight_model::Rgb8) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

/// The name a range is written with. A dimmer range has no QLC+ preset: the
/// reader knows it, and its direction, by its name only, so a name that does
/// not say both gets them ("Fade" → "Fade 0-100%", a reversed "Dimmer 0-100%"
/// → "Dimmer 100-0%").
fn written_name(cap: &Capability) -> String {
    let CapabilityKind::Dimmer { reversed } = cap.kind else {
        return cap.name.clone();
    };
    if dimmer_range_name(&cap.name.to_lowercase()) == Some(reversed) {
        return cap.name.clone();
    }
    let words: String = cap
        .name
        .chars()
        .filter(|c| !c.is_ascii_digit() && !matches!(c, '%' | '-' | '>' | '<'))
        .collect();
    let range = if reversed { "100-0%" } else { "0-100%" };
    match words.split_whitespace().collect::<Vec<_>>().join(" ") {
        w if w.is_empty() => range.to_owned(),
        w => format!("{w} {range}"),
    }
}

fn write_capability(out: &mut String, cap: &Capability) {
    let mut attrs = String::new();
    match &cap.kind {
        CapabilityKind::Color { color, color2 } => match color2 {
            Some(c2) => {
                let _ = write!(
                    attrs,
                    " Preset=\"ColorDoubleMacro\" Res1=\"{}\" Res2=\"{}\"",
                    hex(*color),
                    hex(*c2)
                );
            }
            None => {
                let _ = write!(attrs, " Preset=\"ColorMacro\" Res1=\"{}\"", hex(*color));
            }
        },
        CapabilityKind::Gobo => attrs.push_str(" Preset=\"GoboMacro\""),
        CapabilityKind::ShutterOpen => attrs.push_str(" Preset=\"ShutterOpen\""),
        CapabilityKind::ShutterClosed => attrs.push_str(" Preset=\"ShutterClose\""),
        CapabilityKind::Strobe { hz_min, hz_max } => {
            if hz_min.is_none() && hz_max.is_none() {
                attrs.push_str(" Preset=\"StrobeSlowToFast\"");
            } else {
                attrs.push_str(" Preset=\"StrobeFreqRange\"");
                if let Some(h) = hz_min {
                    let _ = write!(attrs, " Res1=\"{h}\"");
                }
                if let Some(h) = hz_max {
                    let _ = write!(attrs, " Res2=\"{h}\"");
                }
            }
        }
        CapabilityKind::PrismOn => attrs.push_str(" Preset=\"PrismEffectOn\""),
        CapabilityKind::Service { action } => match action {
            ServiceAction::LampOn => attrs.push_str(" Preset=\"LampOn\""),
            ServiceAction::LampOff => attrs.push_str(" Preset=\"LampOff\""),
            ServiceAction::Reset => attrs.push_str(" Preset=\"ResetAll\""),
            ServiceAction::Other => {}
        },
        // QLC+ has no preset for a dimmer range: see `written_name`.
        CapabilityKind::Generic | CapabilityKind::Open | CapabilityKind::Dimmer { .. } => {}
    }
    let _ = writeln!(
        out,
        "  <Capability Min=\"{}\" Max=\"{}\"{attrs}>{}</Capability>",
        cap.min,
        cap.max,
        esc(&written_name(cap))
    );
}

fn write_physical(out: &mut String, indent: &str, p: &Physical) {
    let _ = writeln!(out, "{indent}<Physical>");
    let _ = writeln!(
        out,
        "{indent} <Dimensions Width=\"{}\" Height=\"{}\" Depth=\"{}\"/>",
        p.width_mm, p.height_mm, p.depth_mm
    );
    let _ = writeln!(
        out,
        "{indent} <Lens DegreesMin=\"{}\" DegreesMax=\"{}\"/>",
        p.zoom_min_deg, p.zoom_max_deg
    );
    let _ = writeln!(
        out,
        "{indent} <Focus PanMax=\"{}\" TiltMax=\"{}\"/>",
        p.pan_max_deg, p.tilt_max_deg
    );
    let _ = writeln!(out, "{indent}</Physical>");
}

fn write_mode(out: &mut String, def: &FixtureDefinition, mode: &ModeDef) {
    let _ = writeln!(out, " <Mode Name=\"{}\">", esc(&mode.name));
    for (pos, &idx) in mode.channels.iter().enumerate() {
        let name = def
            .channels
            .get(usize::from(idx))
            .map(|c| c.name.as_str())
            .unwrap_or_default();
        let _ = writeln!(out, "  <Channel Number=\"{pos}\">{}</Channel>", esc(name));
    }
    for head in &mode.heads {
        out.push_str("  <Head>\n");
        for c in &head.channels {
            let _ = writeln!(out, "   <Channel>{c}</Channel>");
        }
        out.push_str("  </Head>\n");
    }
    if let Some(p) = &mode.physical {
        write_physical(out, "  ", p);
    }
    out.push_str(" </Mode>\n");
}

/// Writes a definition as the text of a `.qxf` file.
pub fn write_qxf(def: &FixtureDefinition) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE FixtureDefinition>\n");
    out.push_str("<FixtureDefinition xmlns=\"http://www.qlcplus.org/FixtureDefinition\">\n");
    out.push_str(" <Creator>\n  <Name>KLight fixture editor</Name>\n </Creator>\n");
    let _ = writeln!(
        out,
        " <Manufacturer>{}</Manufacturer>",
        esc(&def.manufacturer)
    );
    let _ = writeln!(out, " <Model>{}</Model>", esc(&def.model));
    let _ = writeln!(out, " <Type>{}</Type>", kind_name(def.kind));
    for ch in &def.channels {
        write_channel(&mut out, ch);
    }
    for mode in &def.modes {
        write_mode(&mut out, def, mode);
    }
    // The global physical data goes after the modes, as QLC+ does for the
    // first mode; the parser reads it from the definition root.
    write_physical(&mut out, " ", &def.physical);
    out.push_str("</FixtureDefinition>\n");
    out
}
