//! DMX values → what a head looks like (the inverse of [`crate::convert`]).
//!
//! The Stage panel (SPEC §7.8) draws the *output*, so it decodes the DMX bytes
//! of a fixture with the same tables the engine used to write them: the same
//! emitter colors as `additive_mix`, the same wheel slots as
//! [`Converter::wheel_options`], the same angles and orientation as the
//! position conversion. Every channel is read with `get`, so a frame that is
//! too short, or a head that lacks a channel, never panics: what cannot be
//! read is simply absent.

use klight_model::{Attribute, CapabilityKind, ChannelDef, Color, Orientation};

use crate::convert::{dmx16_to_degrees, unorient_pan_tilt, Converter};
use crate::profile::Slot;
use crate::shutter_dimmer::{head_intensity, HeadIntensity};

/// What one head looks like for a frame.
#[derive(Debug, Clone, PartialEq)]
pub struct HeadLook {
    /// Linear RGB of the light, at full brightness (the brightness is
    /// `intensity`). `None` when the head tells no color: plain white light.
    pub color: Option<Color>,
    /// `0..=1`: dimmer, or the brightness of the color mix if the head has no
    /// dimmer, and 0 when the shutter is closed.
    pub intensity: f32,
    /// Degrees from the center, in the frame of the show (orientation removed).
    pub pan_deg: Option<f32>,
    pub tilt_deg: Option<f32>,
    /// Full beam angle from the zoom channel; `None` when the head has no
    /// zoom or no physical range (the drawing then uses a default).
    pub beam_deg: Option<f32>,
    /// Flashes per second, when the shutter strobes at a known rate.
    pub strobe_hz: Option<f32>,
    /// Name of the gobo selected, when one is.
    pub gobo: Option<String>,
    pub shutter_open: bool,
}

impl Default for HeadLook {
    fn default() -> Self {
        Self {
            color: None,
            intensity: 1.0,
            pan_deg: None,
            tilt_deg: None,
            beam_deg: None,
            strobe_hz: None,
            gobo: None,
            shutter_open: true,
        }
    }
}

/// Rate (Hz, slowest..fastest) assumed for a strobe range the definition does
/// not give in Hz.
const NOMINAL_STROBE_HZ: (f32, f32) = (1.0, 25.0);

/// The 16-bit value of a slot in the bytes of a fixture (`channels` starts at
/// the fixture address): the coarse byte alone is scaled like the engine
/// does (`v × 257`), with a fine byte the two are joined. `None` if the coarse
/// byte is not in `channels`; a missing fine byte reads as 0.
fn read16(slot: &Slot, channels: &[u8]) -> Option<u16> {
    let coarse = u16::from(*channels.get(usize::from(slot.offset))?);
    Some(match slot.fine {
        Some(f) => (coarse << 8) | u16::from(channels.get(usize::from(f)).copied().unwrap_or(0)),
        None => coarse * 257,
    })
}

fn unit(v: u16) -> f32 {
    f32::from(v) / 65535.0
}

/// The coarse DMX byte a capability range is compared with.
fn byte_of(v: u16) -> u8 {
    u8::try_from(v >> 8).unwrap_or(u8::MAX)
}

fn capability_at(ch: &ChannelDef, byte: u8) -> Option<&klight_model::Capability> {
    ch.capabilities
        .iter()
        .find(|c| c.min.min(c.max) <= byte && byte <= c.min.max(c.max))
}

/// `m⁻¹ · c`, or `None` when the matrix cannot be inverted.
fn uncalibrate(c: Color, m: &[[f32; 3]; 3]) -> Option<Color> {
    let [[a, b, cc], [d, e, f], [g, h, i]] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + cc * (d * h - e * g);
    if !det.is_finite() || det.abs() < 1e-6 {
        return None;
    }
    let inv = [
        [(e * i - f * h), -(b * i - cc * h), (b * f - cc * e)],
        [-(d * i - f * g), (a * i - cc * g), -(a * f - cc * d)],
        [(d * h - e * g), -(a * h - b * g), (a * e - b * d)],
    ];
    Some(
        Color {
            r: (inv[0][0] * c.r + inv[0][1] * c.g + inv[0][2] * c.b) / det,
            g: (inv[1][0] * c.r + inv[1][1] * c.g + inv[1][2] * c.b) / det,
            b: (inv[2][0] * c.r + inv[2][1] * c.g + inv[2][2] * c.b) / det,
        }
        .clamped(),
    )
}

/// Decodes `head` of the fixture `conv` describes from its DMX bytes
/// (`channels[0]` is the channel at the fixture address).
pub fn decode_head(conv: &Converter, head: u16, channels: &[u8]) -> HeadLook {
    let p = conv.profile;
    let channel_of = |s: &Slot| conv.def.channels.get(usize::from(s.channel));
    let read = |a: Attribute| -> Option<u16> {
        let (_, s) = p.find(head, a)?;
        read16(s, channels)
    };
    let mut look = HeadLook::default();

    // ---- Color -------------------------------------------------------------
    let additive = [
        Attribute::Red,
        Attribute::Green,
        Attribute::Blue,
        Attribute::White,
        Attribute::Amber,
    ];
    let has_rgb = [Attribute::Red, Attribute::Green, Attribute::Blue]
        .iter()
        .any(|a| p.has(head, *a));
    let has_cmy = [Attribute::Cyan, Attribute::Magenta, Attribute::Yellow]
        .iter()
        .any(|a| p.has(head, *a));
    let has_additive = additive.iter().any(|a| p.has(head, *a));
    let mut mix: Option<Color> = None;
    let mut brightness_from_mix = false;
    if has_rgb || (has_additive && !has_cmy) {
        let v = |a| read(a).map_or(0.0, unit);
        let (w, a) = (v(Attribute::White), v(Attribute::Amber));
        let raw = Color {
            r: v(Attribute::Red) + w + a,
            g: v(Attribute::Green) + w + 0.5 * a,
            b: v(Attribute::Blue) + w,
        }
        .clamped();
        // White alone says nothing about the color of the light.
        if has_rgb || p.has(head, Attribute::Amber) {
            mix = Some(raw);
        }
        // Without a dimmer channel the engine scales the emitters by a
        // virtual dimmer, so the mix itself carries the brightness.
        if !p.has(head, Attribute::Dimmer) {
            look.intensity = raw.r.max(raw.g).max(raw.b);
            brightness_from_mix = true;
        }
    } else if has_cmy {
        let v = |a| read(a).map_or(0.0, unit);
        mix = Some(
            Color {
                r: 1.0 - v(Attribute::Cyan),
                g: 1.0 - v(Attribute::Magenta),
                b: 1.0 - v(Attribute::Yellow),
            }
            .clamped(),
        );
    } else if let (Some((_, s)), Some(v)) = (
        p.find(head, Attribute::ColorWheel),
        read(Attribute::ColorWheel),
    ) {
        mix = channel_of(s)
            .and_then(|ch| capability_at(ch, byte_of(v)))
            .and_then(|cap| match cap.kind {
                CapabilityKind::Color { color, color2 } => {
                    let a = Color::from_srgb8(color);
                    Some(match color2 {
                        Some(c2) => {
                            let b = Color::from_srgb8(c2);
                            Color::new((a.r + b.r) / 2.0, (a.g + b.g) / 2.0, (a.b + b.b) / 2.0)
                        }
                        None => a,
                    })
                }
                CapabilityKind::Open => Some(Color::WHITE),
                _ => None,
            });
    }
    if let Some(c) = mix {
        let c = match conv.calibration.and_then(|cal| uncalibrate(c, &cal.matrix)) {
            Some(u) => u,
            None => c,
        };
        if brightness_from_mix {
            let m = c.r.max(c.g).max(c.b);
            look.intensity = m;
            look.color = Some(if m > 0.0 {
                Color::new(c.r / m, c.g / m, c.b / m)
            } else {
                c
            });
        } else {
            look.color = Some(c);
        }
    }

    // ---- Intensity ---------------------------------------------------------
    let intensity = head_intensity(conv.def, p, head);
    match intensity {
        HeadIntensity::Dimmer { .. } => {
            if let Some(v) = read(Attribute::Dimmer) {
                look.intensity = unit(v);
            }
        }
        _ if brightness_from_mix => {}
        _ => look.intensity = 1.0,
    }

    // ---- Shutter and strobe ------------------------------------------------
    // The shared channel that holds the dimmer, and the shutter channel.
    let shared = match intensity {
        HeadIntensity::Shared { slot, .. } => p.slots.get(usize::from(slot)),
        _ => None,
    };
    let shutter = p
        .find(head, Attribute::Shutter)
        .map(|(_, s)| s)
        .filter(|s| shared.is_none_or(|d| d.offset != s.offset));
    for (s, v) in [shared, shutter]
        .into_iter()
        .flatten()
        .filter_map(|s| Some((s, read16(s, channels)?)))
    {
        let byte = byte_of(v);
        if let Some(cap) = channel_of(s).and_then(|ch| capability_at(ch, byte)) {
            match cap.kind {
                CapabilityKind::ShutterClosed => look.shutter_open = false,
                // The head's intensity, from the dimmer range it shares.
                CapabilityKind::Dimmer { .. } => {
                    if let HeadIntensity::Shared { range, .. } = intensity {
                        if let Some(level) = range.level_of(byte) {
                            look.intensity = level;
                        }
                    }
                }
                // A range over the bottom of the channel with no rate ("slow
                // to fast" on 0..=255) has no value for "no strobe": at 0
                // the strobe is off.
                CapabilityKind::Strobe {
                    hz_min: None,
                    hz_max: None,
                } if byte == 0 => {}
                CapabilityKind::Strobe { hz_min, hz_max } => {
                    // A definition that gives no rate (QLC+ "slow to fast")
                    // gets a nominal one across the range.
                    let lo = hz_min.unwrap_or(NOMINAL_STROBE_HZ.0);
                    let hi = hz_max.unwrap_or(NOMINAL_STROBE_HZ.1);
                    let span = f32::from(cap.max) - f32::from(cap.min);
                    let t = if span.abs() < f32::EPSILON {
                        0.0
                    } else {
                        ((f32::from(byte) - f32::from(cap.min)) / span).clamp(0.0, 1.0)
                    };
                    let hz = lo + t * (hi - lo);
                    if hz.is_finite() && hz > 0.0 {
                        look.strobe_hz = Some(hz);
                    }
                }
                _ => {}
            }
        }
    }
    if !look.shutter_open {
        look.intensity = 0.0;
    }

    // ---- Position ----------------------------------------------------------
    let range = p.physical;
    let angle = |a: Attribute, max_deg: f32| -> Option<f32> {
        if !max_deg.is_finite() || max_deg <= 0.0 {
            return None;
        }
        read(a).map(|v| dmx16_to_degrees(v, max_deg))
    };
    let pan_ch = angle(Attribute::Pan, range.pan_max_deg);
    let tilt_ch = angle(Attribute::Tilt, range.tilt_max_deg);
    if pan_ch.is_some() || tilt_ch.is_some() {
        let o: Orientation = conv.orientation;
        let (pan, tilt) = unorient_pan_tilt(o, pan_ch.unwrap_or(0.0), tilt_ch.unwrap_or(0.0));
        // The show's pan comes from the tilt channel on a swapped fixture.
        let (pan_src, tilt_src) = if o.swap_pan_tilt {
            (tilt_ch, pan_ch)
        } else {
            (pan_ch, tilt_ch)
        };
        look.pan_deg = pan_src.map(|_| pan);
        look.tilt_deg = tilt_src.map(|_| tilt);
    }

    // ---- Zoom --------------------------------------------------------------
    let span = range.zoom_max_deg - range.zoom_min_deg;
    if span.is_finite() && span > 0.0 {
        look.beam_deg = read(Attribute::Zoom).map(|v| range.zoom_min_deg + unit(v) * span);
    }

    // ---- Gobo --------------------------------------------------------------
    if let (Some((_, s)), Some(v)) = (p.find(head, Attribute::Gobo), read(Attribute::Gobo)) {
        look.gobo = channel_of(s)
            .and_then(|ch| capability_at(ch, byte_of(v)))
            .filter(|cap| cap.kind == CapabilityKind::Gobo)
            .map(|cap| cap.name.clone());
    }
    look
}
