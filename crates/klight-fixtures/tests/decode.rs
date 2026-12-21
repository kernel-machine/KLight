//! Decoding is the inverse of `Converter::resolve` (SPEC §7.8): what the
//! engine writes for an intention decodes back to it, within the DMX
//! resolution, for every fixture of the test library.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use klight_fixtures::convert::Resolved;
use klight_fixtures::shutter_dimmer::{head_intensity, HeadIntensity};
use klight_fixtures::{decode_head, Converter, FixtureProfile, HeadLook};
use klight_model::patch::ColorCalibration;
use klight_model::{
    Attribute, AttributeValue, Capability, CapabilityKind, Color, FixtureDefinition, Orientation,
};
use proptest::prelude::*;

fn library() -> Vec<FixtureDefinition> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "qxf") {
            out.push(klight_fixtures::parse_qxf(&std::fs::read_to_string(&p).unwrap()).unwrap());
        }
    }
    out
}

fn by_name(file: &str) -> FixtureDefinition {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(format!("{file}.qxf"));
    klight_fixtures::parse_qxf(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Writes what the engine would write for `values` into a frame.
fn encode(conv: &Converter, head: u16, values: &[AttributeValue]) -> Vec<u8> {
    let mut frame = vec![0u8; usize::from(conv.profile.footprint)];
    // Defaults first, like the engine does for what nobody sets.
    for s in &conv.profile.slots {
        if let Some(b) = frame.get_mut(usize::from(s.offset)) {
            *b = (s.default >> 8) as u8;
        }
    }
    let mut out = Vec::new();
    for v in values {
        conv.resolve(head, v, &mut out).unwrap();
    }
    let shared = match head_intensity(conv.def, conv.profile, head) {
        HeadIntensity::Shared { slot, range } => Some((slot, range)),
        _ => None,
    };
    for r in out {
        match r {
            Resolved::Slot { slot, value } => {
                let s = &conv.profile.slots[usize::from(slot)];
                frame[usize::from(s.offset)] = (value >> 8) as u8;
                if let Some(f) = s.fine {
                    frame[usize::from(f)] = (value & 0xff) as u8;
                }
            }
            // A shared dimmer: the engine puts the level in its range.
            Resolved::VirtualDimmer { value } => {
                if let Some((slot, range)) = shared {
                    let s = &conv.profile.slots[usize::from(slot)];
                    frame[usize::from(s.offset)] = range.dmx(value);
                }
            }
        }
    }
    frame
}

fn conv<'a>(
    def: &'a FixtureDefinition,
    profile: &'a FixtureProfile,
    orientation: Orientation,
    calibration: Option<&'a ColorCalibration>,
) -> Converter<'a> {
    Converter {
        def,
        profile,
        orientation,
        calibration,
    }
}

fn effective(look: &HeadLook) -> Color {
    let c = look.color.unwrap_or(Color::WHITE);
    Color::new(
        c.r * look.intensity,
        c.g * look.intensity,
        c.b * look.intensity,
    )
}

fn close(a: Color, b: Color, tol: f32) -> bool {
    (a.r - b.r).abs() <= tol && (a.g - b.g).abs() <= tol && (a.b - b.b).abs() <= tol
}

#[test]
fn colors_come_back_for_every_additive_and_cmy_fixture() {
    let colors = [
        Color::new(1.0, 0.0, 0.0),
        Color::new(0.2, 0.7, 0.4),
        Color::new(0.5, 0.5, 0.5),
        Color::new(1.0, 0.6, 0.0),
        Color::new(0.0, 0.0, 0.0),
    ];
    let mut checked = 0;
    for def in library() {
        for mode in &def.modes {
            let profile = FixtureProfile::build(&def, mode);
            for head in 0..profile.head_count() {
                let additive_or_cmy = [klight_model::Attribute::Red, klight_model::Attribute::Cyan]
                    .iter()
                    .any(|a| profile.has(head, *a));
                if !additive_or_cmy {
                    continue;
                }
                let c = conv(&def, &profile, Orientation::default(), None);
                for color in colors {
                    let frame = encode(
                        &c,
                        head,
                        &[
                            AttributeValue::Intensity { level: 1.0 },
                            AttributeValue::Color { color },
                        ],
                    );
                    let look = decode_head(&c, head, &frame);
                    assert!(
                        close(effective(&look), color, 0.01),
                        "{} {:?}: {color:?} → {look:?}",
                        def.model,
                        mode.name
                    );
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 20, "{checked}");
}

#[test]
fn a_wheel_decodes_to_the_color_of_the_nearest_slot() {
    let def = by_name("Test-Color-Wheel");
    let mode = def.modes.first().unwrap();
    let profile = FixtureProfile::build(&def, mode);
    let c = conv(&def, &profile, Orientation::default(), None);
    let options = c.wheel_options(0).unwrap();
    assert!(options.len() > 2);
    for (slot_color, _) in &options {
        let frame = encode(&c, 0, &[AttributeValue::Color { color: *slot_color }]);
        let look = decode_head(&c, 0, &frame);
        assert!(
            close(look.color.unwrap(), *slot_color, 0.001),
            "{slot_color:?} → {look:?}"
        );
    }
}

#[test]
fn a_calibrated_fixture_decodes_to_the_color_asked_for() {
    let def = by_name("Generic-RGB-Par");
    let mode = def.modes.first().unwrap();
    let profile = FixtureProfile::build(&def, mode);
    let cal = ColorCalibration {
        matrix: [[0.9, 0.1, 0.0], [0.0, 1.0, 0.0], [0.05, 0.0, 0.8]],
    };
    let c = conv(&def, &profile, Orientation::default(), Some(&cal));
    let color = Color::new(0.4, 0.5, 0.3);
    let frame = encode(&c, 0, &[AttributeValue::Color { color }]);
    assert!(close(effective(&decode_head(&c, 0, &frame)), color, 0.02));
    // A matrix that cannot be inverted draws what the fixture emits.
    let flat = ColorCalibration {
        matrix: [[0.0; 3]; 3],
    };
    let c = conv(&def, &profile, Orientation::default(), Some(&flat));
    let frame = vec![255, 0, 0];
    let look = decode_head(&c, 0, &frame);
    assert!(close(effective(&look), Color::RED, 0.001), "{look:?}");
}

#[test]
fn dimmer_zero_is_dark_whatever_the_color() {
    let def = by_name("Generic-RGBW-Dimmer-Par");
    let mode = def.modes.first().unwrap();
    let profile = FixtureProfile::build(&def, mode);
    let c = conv(&def, &profile, Orientation::default(), None);
    let frame = encode(
        &c,
        0,
        &[
            AttributeValue::Intensity { level: 0.0 },
            AttributeValue::Color {
                color: Color::WHITE,
            },
        ],
    );
    let look = decode_head(&c, 0, &frame);
    assert_eq!(look.intensity, 0.0);
    assert!(look.color.is_some());
}

#[test]
fn missing_channels_and_short_frames_do_not_panic() {
    for def in library() {
        for mode in &def.modes {
            let profile = FixtureProfile::build(&def, mode);
            let c = conv(&def, &profile, Orientation::default(), None);
            for head in 0..=profile.head_count() + 1 {
                for len in [0usize, 1, 2, 3, 512] {
                    let frame = vec![255u8; len];
                    let look = decode_head(&c, head, &frame);
                    assert!((0.0..=1.0).contains(&look.intensity), "{look:?}");
                }
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn pan_and_tilt_come_back_for_every_orientation(
        pan in -60.0f32..60.0,
        tilt in -60.0f32..60.0,
        invert_pan: bool,
        invert_tilt: bool,
        swap_pan_tilt: bool,
        upside_down: bool,
    ) {
        let def = by_name("Test-Spot-Moving-Head");
        let mode = def.modes.first().unwrap();
        let profile = FixtureProfile::build(&def, mode);
        let o = Orientation { invert_pan, invert_tilt, swap_pan_tilt, upside_down };
        let c = conv(&def, &profile, o, None);
        let frame = encode(&c, 0, &[AttributeValue::Position { pan, tilt }]);
        let look = decode_head(&c, 0, &frame);
        let range = profile.physical.pan_max_deg.min(profile.physical.tilt_max_deg);
        let tol = range / 255.0 + 0.01;
        prop_assert!((look.pan_deg.unwrap() - pan).abs() <= tol, "{look:?} vs {pan}");
        prop_assert!((look.tilt_deg.unwrap() - tilt).abs() <= tol, "{look:?} vs {tilt}");
    }

    #[test]
    fn any_bytes_decode_to_a_sane_look(frame in proptest::collection::vec(any::<u8>(), 0..40)) {
        for def in library() {
            for mode in &def.modes {
                let profile = FixtureProfile::build(&def, mode);
                let c = conv(&def, &profile, Orientation::default(), None);
                for head in 0..profile.head_count() {
                    let look = decode_head(&c, head, &frame);
                    prop_assert!((0.0..=1.0).contains(&look.intensity));
                    if let Some(col) = look.color {
                        prop_assert!([col.r, col.g, col.b].iter().all(|v| (0.0..=1.0).contains(v)));
                    }
                }
            }
        }
    }
}

#[test]
fn shutter_strobe_and_gobo_are_read_from_their_capabilities() {
    use klight_model::StrobeValue;
    let def = by_name("Test-Spot-Moving-Head");
    let mode = def.modes.first().unwrap();
    let profile = FixtureProfile::build(&def, mode);
    let c = conv(&def, &profile, Orientation::default(), None);

    let frame = encode(
        &c,
        0,
        &[
            AttributeValue::Intensity { level: 1.0 },
            AttributeValue::Strobe {
                strobe: StrobeValue::Closed,
            },
        ],
    );
    let look = decode_head(&c, 0, &frame);
    assert!(!look.shutter_open);
    assert_eq!(look.intensity, 0.0, "a closed shutter is dark");

    let frame = encode(
        &c,
        0,
        &[
            AttributeValue::Intensity { level: 1.0 },
            AttributeValue::Strobe {
                strobe: StrobeValue::Hz(10.0),
            },
        ],
    );
    let look = decode_head(&c, 0, &frame);
    assert!(look.shutter_open);
    // 8-bit channel: the rate is quantised to 1/192 of 19.5 Hz.
    assert!((look.strobe_hz.unwrap() - 10.0).abs() < 0.2, "{look:?}");

    let frame = encode(
        &c,
        0,
        &[AttributeValue::Gobo {
            name: "Stars".into(),
        }],
    );
    assert_eq!(decode_head(&c, 0, &frame).gobo.as_deref(), Some("Stars"));
    let frame = encode(
        &c,
        0,
        &[AttributeValue::Gobo {
            name: "open".into(),
        }],
    );
    assert_eq!(decode_head(&c, 0, &frame).gobo, None);
}

#[test]
fn a_strobe_without_hz_in_the_definition_gets_a_nominal_rate() {
    // "Strobe from slow to fast" (8..250) gives no Hz in the QLC+ file.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/qlcplus/AFX/AFX-Spot-180-LED.qxf");
    let def = klight_fixtures::parse_qxf(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mode = def.modes.first().unwrap();
    let profile = FixtureProfile::build(&def, mode);
    let c = conv(&def, &profile, Orientation::default(), None);
    let slot = profile
        .slots
        .iter()
        .find(|s| def.channels[usize::from(s.channel)].name == "Strobe")
        .unwrap();
    let rate = |byte: u8| {
        let mut frame = vec![0u8; usize::from(profile.footprint)];
        frame[usize::from(slot.offset)] = byte;
        decode_head(&c, 0, &frame).strobe_hz
    };
    assert_eq!(rate(0), None, "open");
    let slow = rate(9).unwrap();
    let fast = rate(250).unwrap();
    assert!(slow > 0.0 && fast > slow, "{slow} {fast}");
    assert_eq!(rate(255), None, "open again");
}

#[test]
fn a_strobe_over_the_whole_channel_is_off_at_zero() {
    // "Strobe (Slow to fast)" on 0..=255 with no Hz and no open range, as
    // many LED bars have it: at 0 the light is steady.
    let mut def = by_name("Test-Spot-Moving-Head");
    let mode = def.modes.first().unwrap().clone();
    let profile = FixtureProfile::build(&def, &mode);
    let slot = profile
        .slots
        .iter()
        .find(|s| def.channels[usize::from(s.channel)].attribute == Attribute::Shutter)
        .unwrap();
    let mut rate = |byte: u8, hz: Option<f32>| {
        def.channels[usize::from(slot.channel)].capabilities = vec![Capability {
            min: 0,
            max: 255,
            name: "Strobe (Slow to fast)".into(),
            kind: CapabilityKind::Strobe {
                hz_min: hz,
                hz_max: hz.map(|h| h * 10.0),
            },
        }];
        let c = conv(&def, &profile, Orientation::default(), None);
        let mut frame = vec![0u8; usize::from(profile.footprint)];
        frame[usize::from(slot.offset)] = byte;
        let look = decode_head(&c, 0, &frame);
        assert!(look.shutter_open);
        look.strobe_hz
    };
    assert_eq!(rate(0, None), None, "off");
    assert!(rate(1, None).is_some_and(|hz| hz > 0.0));
    assert_eq!(rate(255, None), Some(25.0));
    assert_eq!(rate(0, Some(2.0)), Some(2.0), "a rate given is kept");
}

#[test]
fn a_dimmer_range_of_the_shutter_is_the_intensity() {
    // 0-4 blackout, 5-131 dimmer, 132-252 strobe, 253-255 open on its
    // shutter channel (offset 3).
    let def = by_name("Test-Shutter-Dimmer-Spot");
    let mode = def.mode("4 Channel").unwrap();
    let profile = FixtureProfile::build(&def, mode);
    let c = conv(&def, &profile, Orientation::default(), None);
    let look = |shutter: u8| {
        let mut frame = vec![0u8; 4];
        frame[3] = shutter;
        decode_head(&c, 0, &frame)
    };
    assert!((look(68).intensity - 0.5).abs() < 0.01);
    assert_eq!(look(131).intensity, 1.0);
    assert_eq!(look(2).intensity, 0.0, "closed");
    assert_eq!(look(254).intensity, 1.0, "open");
}
