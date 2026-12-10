//! Dimmer range inside a shared channel (SPEC §7.4): some heads have no
//! plain dimmer channel, but one byte that holds "blackout, dimmer 0–100%,
//! strobe, open": the shutter channel of the American DJ Auto Spot 150, or
//! the "dimmer/strobe" channel of many LED washes. Here, in the model, so that
//! the engine and what the UI is told a light can do read it the same way.

use crate::fixture_def::{Attribute, CapabilityKind, ChannelDef};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture_def::{Capability, ChannelByte};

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
}
