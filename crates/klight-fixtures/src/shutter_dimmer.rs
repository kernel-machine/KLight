//! Dimmer range inside a shared channel (SPEC §7.4): some heads have no
//! plain dimmer channel, but one byte that holds "blackout, dimmer 0–100%,
//! strobe, open": the shutter channel of the American DJ Auto Spot 150, or
//! the "dimmer/strobe" channel of many LED washes.

use klight_model::{Attribute, FixtureDefinition};

use crate::profile::FixtureProfile;

pub use klight_model::shutter_dimmer::ShutterDimmer;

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
