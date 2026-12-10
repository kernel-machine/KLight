//! Dimmer range inside a shared channel (SPEC §7.4): some heads have no
//! plain dimmer channel, but one byte that holds "blackout, dimmer 0–100%,
//! strobe, open": the shutter channel of the American DJ Auto Spot 150, or
//! the "dimmer/strobe" channel of many LED washes.

use klight_model::{Attribute, CapabilityKind, ChannelDef, FixtureDefinition};

use crate::profile::FixtureProfile;

/// Where intensity goes on a shared channel with a dimmer range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShutterDimmer {
    /// The value that closes the shutter, if the channel has one.
    pub closed: Option<u8>,
    /// The lowest and highest byte of the dimmer range.
    pub low: u8,
    pub high: u8,
    /// The range goes from 100% (`low`) down to 0% (`high`).
    pub reversed: bool,
}

impl ShutterDimmer {
    /// The dimmer range of a shared channel: a shutter channel with one, or a
    /// dimmer channel that also strobes. `None` on any other channel: a plain
    /// dimmer takes the level as it is, also when its ends are named "off"
    /// or "full".
    pub fn of(ch: &ChannelDef) -> Option<Self> {
        let shared = match ch.attribute {
            Attribute::Shutter => true,
            Attribute::Dimmer => ch
                .capabilities
                .iter()
                .any(|c| matches!(c.kind, CapabilityKind::Strobe { .. })),
            _ => false,
        };
        if !shared {
            return None;
        }
        // The widest one: "dimmer 100%" next to a strobe is a point, not the
        // range.
        let (dimmer, reversed) = ch
            .capabilities
            .iter()
            .filter_map(|c| match c.kind {
                CapabilityKind::Dimmer { reversed } => Some((c, reversed)),
                _ => None,
            })
            .max_by_key(|(c, _)| c.max.abs_diff(c.min))?;
        let closed = ch
            .capabilities
            .iter()
            .find(|c| c.kind == CapabilityKind::ShutterClosed)
            .map(|c| c.midpoint());
        Some(ShutterDimmer {
            closed,
            low: dimmer.min.min(dimmer.max),
            high: dimmer.min.max(dimmer.max),
            reversed,
        })
    }

    /// The byte for an intensity `level` (16 bit): nothing closes the
    /// shutter, anything else is a point of the dimmer range.
    pub fn dmx(&self, level: u16) -> u8 {
        if level == 0 {
            return self.dark();
        }
        let span = u32::from(self.high.saturating_sub(self.low));
        let step = (u32::from(level) * span + 32767) / 65535;
        let step = u8::try_from(step).unwrap_or(u8::MAX);
        if self.reversed {
            self.high.saturating_sub(step)
        } else {
            self.low.saturating_add(step)
        }
    }

    /// The byte when the head must be dark (blackout, or a level of 0).
    pub fn dark(&self) -> u8 {
        match (self.closed, self.reversed) {
            (Some(c), _) => c,
            (None, false) => self.low,
            (None, true) => self.high,
        }
    }

    /// Intensity (0..1) a byte of the channel gives, when it is in the
    /// dimmer range.
    pub fn level_of(&self, byte: u8) -> Option<f32> {
        if byte < self.low || byte > self.high {
            return None;
        }
        let span = f32::from(self.high.saturating_sub(self.low));
        if span <= 0.0 {
            return Some(1.0);
        }
        let t = f32::from(byte.saturating_sub(self.low)) / span;
        Some(if self.reversed { 1.0 - t } else { t })
    }
}

/// Whether the name of a range of a shutter or dimmer channel says it is a
/// dimmer range, and whether it runs from bright to dark (QLC+ has no preset
/// for it). `None` when it is something else.
pub fn dimmer_range_name(lname: &str) -> Option<bool> {
    let other = [
        "strob", "puls", "sound", "music", "sensi", "speed", "curve", "program", "macro",
    ];
    if other.iter().any(|w| lname.contains(w)) {
        return None;
    }
    let named = lname.contains("dimm") || lname.contains("intensity");
    // "0 to 100 %", "100-0%": the first two numbers tell the direction.
    let mut numbers = lname
        .split(|c: char| !c.is_ascii_digit())
        .filter(|n| !n.is_empty());
    let (first, second) = (numbers.next(), numbers.next());
    let percent = lname.contains('%');
    match (first, second) {
        (Some("100"), Some("0")) if named || percent => Some(true),
        (Some("0"), Some("100")) if named || percent => Some(false),
        _ if lname.contains("bright to dark") => Some(true),
        _ if lname.contains("dark to bright") => Some(false),
        _ if named => Some(false),
        _ => None,
    }
}

/// How a head is given its intensity (SPEC §7.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadIntensity {
    /// A dimmer channel (profile slot) that takes the level as it is.
    Dimmer { slot: u16 },
    /// A shared channel (profile slot) with a dimmer range.
    Shared { slot: u16, range: ShutterDimmer },
    /// No intensity channel: a virtual dimmer scales the color emitters.
    Virtual,
    /// Nothing can make the head brighter or darker.
    None,
}

/// How `head` of a fixture is given its intensity.
pub fn head_intensity(
    def: &FixtureDefinition,
    profile: &FixtureProfile,
    head: u16,
) -> HeadIntensity {
    let channel = |s: &crate::Slot| def.channels.get(usize::from(s.channel));
    if let Some((slot, s)) = profile.find(head, Attribute::Dimmer) {
        // A 16-bit dimmer is a dimmer: a shared channel is one byte.
        if s.fine.is_some() {
            return HeadIntensity::Dimmer { slot };
        }
        return match channel(s).and_then(ShutterDimmer::of) {
            Some(range) => HeadIntensity::Shared { slot, range },
            None => HeadIntensity::Dimmer { slot },
        };
    }
    let has_color = profile.heads.get(usize::from(head)).is_some_and(|h| {
        h.slots.iter().any(|&s| {
            profile
                .slots
                .get(usize::from(s))
                .is_some_and(|s| s.attribute.is_additive_color())
        })
    });
    if has_color {
        return HeadIntensity::Virtual;
    }
    profile
        .find(head, Attribute::Shutter)
        .and_then(|(slot, s)| {
            channel(s)
                .and_then(ShutterDimmer::of)
                .map(|range| HeadIntensity::Shared { slot, range })
        })
        .unwrap_or(HeadIntensity::None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use klight_model::{Capability, ChannelByte};

    fn cap(min: u8, max: u8, name: &str, kind: CapabilityKind) -> Capability {
        Capability {
            min,
            max,
            name: name.into(),
            kind,
        }
    }

    fn strobe() -> CapabilityKind {
        CapabilityKind::Strobe {
            hz_min: None,
            hz_max: None,
        }
    }

    const DIMMER: CapabilityKind = CapabilityKind::Dimmer { reversed: false };

    fn auto_spot_shutter() -> ChannelDef {
        ChannelDef {
            name: "Shutter / Dimmer".into(),
            attribute: Attribute::Shutter,
            byte: ChannelByte::Coarse,
            default: 0,
            capabilities: vec![
                cap(0, 4, "Blackout", CapabilityKind::ShutterClosed),
                cap(5, 131, "Dimmer 0-100%", DIMMER),
                cap(132, 252, "Strobe", strobe()),
                cap(253, 255, "Open", CapabilityKind::ShutterOpen),
            ],
        }
    }

    /// The dimmer range of one channel, parsed from the QLC+ XML of its
    /// capabilities (`group`: the channel's QLC+ group).
    fn range_of(group: &str, capabilities: &str) -> Option<ShutterDimmer> {
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<FixtureDefinition xmlns="http://www.qlcplus.org/FixtureDefinition">
 <Manufacturer>Test</Manufacturer><Model>Shared</Model><Type>Moving Head</Type>
 <Channel Name="Shared"><Group Byte="0">{group}</Group>{capabilities}</Channel>
 <Mode Name="1"><Channel Number="0">Shared</Channel></Mode>
</FixtureDefinition>"#
        );
        let def = crate::parse_qxf(&xml).unwrap();
        ShutterDimmer::of(def.channels.first().unwrap())
    }

    #[test]
    fn levels_map_into_the_dimmer_range() {
        let d = ShutterDimmer::of(&auto_spot_shutter()).unwrap();
        assert_eq!(d.closed, Some(2));
        assert_eq!(d.dmx(0), 2);
        assert_eq!(d.dmx(u16::MAX), 131);
        assert_eq!(d.dmx(1), 5);
        assert_eq!(d.dmx(32768), 68);
        assert_eq!(d.dark(), 2);
    }

    #[test]
    fn a_reversed_range_runs_from_bright_to_dark() {
        let mut ch = auto_spot_shutter();
        ch.capabilities[1].kind = CapabilityKind::Dimmer { reversed: true };
        let d = ShutterDimmer::of(&ch).unwrap();
        assert_eq!(d.dmx(u16::MAX), 5);
        assert_eq!(d.dmx(1), 131);
        assert_eq!(d.level_of(5), Some(1.0));
        assert_eq!(d.level_of(131), Some(0.0));
    }

    #[test]
    fn bytes_read_back_as_levels() {
        let d = ShutterDimmer::of(&auto_spot_shutter()).unwrap();
        assert_eq!(d.level_of(131), Some(1.0));
        assert_eq!(d.level_of(5), Some(0.0));
        assert_eq!(d.level_of(200), None);
        assert_eq!(d.level_of(2), None);
    }

    #[test]
    fn a_plain_dimmer_is_not_shared() {
        let mut ch = auto_spot_shutter();
        ch.attribute = Attribute::Dimmer;
        assert!(ShutterDimmer::of(&ch).is_some(), "it strobes: shared");
        ch.capabilities.retain(|c| c.kind == DIMMER);
        assert_eq!(ShutterDimmer::of(&ch), None);
    }

    #[test]
    fn only_a_channel_with_a_dimmer_range() {
        let mut ch = auto_spot_shutter();
        ch.capabilities.retain(|c| c.kind != DIMMER);
        assert_eq!(ShutterDimmer::of(&ch), None);
        let mut ch = auto_spot_shutter();
        ch.attribute = Attribute::Gobo;
        assert_eq!(ShutterDimmer::of(&ch), None);
    }

    #[test]
    fn names_of_dimmer_ranges() {
        for (name, expected) in [
            ("dimmer 0-100%", Some(false)),
            ("dimmer [0% > 100%]", Some(false)),
            ("light intensity from 0% to 100%", Some(false)),
            ("0 to 100 %", Some(false)),
            ("100-0%", Some(true)),
            ("dimmer dark to bright", Some(false)),
            (
                "open gradually from black to full open (dimming)",
                Some(false),
            ),
            ("dimmer", Some(false)),
            ("strobe 0% to 100 %", None),
            ("music control (microphone sensitivity 0-100%)", None),
            ("shutter open", None),
        ] {
            assert_eq!(dimmer_range_name(name), expected, "{name}");
        }
    }

    // The ranges below are those of QLC+ definitions (named in comments).

    #[test]
    fn a_shutter_with_a_dimmer_range() {
        // American DJ Auto Spot 150.
        let d = range_of(
            "Shutter",
            r#"<Capability Min="0" Max="4" Preset="ShutterClose">Blackout</Capability>
               <Capability Min="5" Max="131">Dimmer 0-100%</Capability>
               <Capability Min="132" Max="252" Preset="StrobeSlowToFast">Strobe slow-fast</Capability>
               <Capability Min="253" Max="255" Preset="ShutterOpen">Open</Capability>"#,
        );
        assert_eq!(
            d,
            Some(ShutterDimmer {
                closed: Some(2),
                low: 5,
                high: 131,
                reversed: false
            })
        );
    }

    #[test]
    fn a_dimmer_channel_that_strobes_above_its_range() {
        // Contest Tri4U: no presets at all.
        let d = range_of(
            "Intensity",
            r#"<Capability Min="0" Max="0">Black-out</Capability>
               <Capability Min="1" Max="189">Dimmer</Capability>
               <Capability Min="190" Max="250">Strobe (slow to fast)</Capability>
               <Capability Min="251" Max="255">Full-on</Capability>"#,
        )
        .unwrap();
        assert_eq!(
            (d.closed, d.low, d.high, d.reversed),
            (Some(0), 1, 189, false)
        );
    }

    #[test]
    fn a_dimmer_range_from_100_down_to_0() {
        // Chauvet MiN Wash.
        let d = range_of(
            "Intensity",
            r#"<Capability Min="0" Max="7" Preset="ShutterClose">Closed</Capability>
               <Capability Min="8" Max="134">100-0%</Capability>
               <Capability Min="135" Max="239" Preset="StrobeSlowToFast">Strobe</Capability>
               <Capability Min="240" Max="255" Preset="ShutterOpen">Open</Capability>"#,
        )
        .unwrap();
        assert_eq!((d.low, d.high, d.reversed), (8, 134, true));
    }

    #[test]
    fn the_name_wins_over_a_shutter_open_preset() {
        // American DJ Accu Roller 250.
        let d = range_of(
            "Shutter",
            r#"<Capability Min="0" Max="31" Preset="ShutterClose">Shutter close</Capability>
               <Capability Min="32" Max="63" Preset="ShutterOpen">Dimmer</Capability>
               <Capability Min="64" Max="95" Preset="StrobeSlowToFast">Strobe (slow to fast)</Capability>
               <Capability Min="96" Max="127" Preset="ShutterOpen">Shutter open</Capability>"#,
        )
        .unwrap();
        assert_eq!((d.low, d.high), (32, 63));
        // PR Lighting Pilot 150: "dimming".
        let d = range_of(
            "Shutter",
            r#"<Capability Min="0" Max="21">Black-out</Capability>
               <Capability Min="22" Max="110">Open gradually from black to full open (dimming)</Capability>
               <Capability Min="111" Max="135">Open</Capability>
               <Capability Min="136" Max="247">Strobe adjust from slow to fast</Capability>"#,
        )
        .unwrap();
        assert_eq!((d.low, d.high), (22, 110));
    }

    #[test]
    fn music_control_is_not_a_dimmer_range() {
        // Cameo Multi PAR 3.
        let d = range_of(
            "Intensity",
            r#"<Capability Min="0" Max="0">Preset colour in channels 1 - 4</Capability>
               <Capability Min="1" Max="128">Music control (microphone sensitivity 0 - 100%)</Capability>
               <Capability Min="129" Max="255">Stroboscope (rate 0 - 100%)</Capability>"#,
        );
        assert_eq!(d, None);
    }

    #[test]
    fn a_dimmer_that_only_closes_or_opens_is_plain() {
        // "Off" and "Full" at the ends of a dimmer are not a strobe.
        let d = range_of(
            "Intensity",
            r#"<Capability Min="0" Max="0">Off</Capability>
               <Capability Min="1" Max="250">Dimmer</Capability>
               <Capability Min="251" Max="255">Full on</Capability>"#,
        );
        assert_eq!(d, None);
    }

    #[test]
    fn a_16_bit_dimmer_is_never_shared() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<FixtureDefinition xmlns="http://www.qlcplus.org/FixtureDefinition">
 <Manufacturer>Test</Manufacturer><Model>Fine</Model><Type>Moving Head</Type>
 <Channel Name="Dimmer"><Group Byte="0">Intensity</Group>
  <Capability Min="0" Max="200">Dimmer</Capability>
  <Capability Min="201" Max="255">Strobe slow to fast</Capability>
 </Channel>
 <Channel Name="Dimmer fine" Preset="IntensityMasterDimmerFine"/>
 <Mode Name="2"><Channel Number="0">Dimmer</Channel><Channel Number="1">Dimmer fine</Channel></Mode>
</FixtureDefinition>"#;
        let def = crate::parse_qxf(xml).unwrap();
        let profile = FixtureProfile::build(&def, def.modes.first().unwrap());
        assert_eq!(
            head_intensity(&def, &profile, 0),
            HeadIntensity::Dimmer { slot: 0 }
        );
    }
}
