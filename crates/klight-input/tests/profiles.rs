#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Every shipped profile loads, and "green widget active" yields exact bytes.

use klight_input::*;
use klight_model::input_map::InputMessage;
use klight_model::Rgb8;

#[test]
fn shipped_profiles_render_green_active() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles/controllers");
    let profiles = load_profiles(&dir);
    assert_eq!(
        profiles.len(),
        std::fs::read_dir(&dir).unwrap().count(),
        "a profile failed to load"
    );
    let note = InputMessage::MidiNote {
        channel: 0,
        note: 11,
    };
    let green = Rgb8::new(0, 255, 0);
    let expected: &[(&str, Vec<u8>)] = &[
        ("generic-on-off", vec![0x90, 11, 127]),
        ("akai-apc-mini", vec![0x90, 11, 1]),
        // Programmer's reference manuals, "LED lighting SysEx message": header,
        // command 03, lighting type 03 (RGB), LED index, R, G, B (0-127).
        (
            "novation-launchpad-mini-mk3",
            vec![
                0xF0, 0x00, 0x20, 0x29, 0x02, 0x0D, 0x03, 0x03, 11, 0, 127, 0, 0xF7,
            ],
        ),
        (
            "novation-launchpad-pro-mk3",
            vec![
                0xF0, 0x00, 0x20, 0x29, 0x02, 0x0E, 0x03, 0x03, 11, 0, 127, 0, 0xF7,
            ],
        ),
        // APC mini mk2 Communications Protocol v1.0, "RGB LED Color Lighting":
        // F0 47 7F 4F 24, length 00 08, start pad, end pad, R G B as MSB/LSB, F7.
        // Green is 255 = MSB 01, LSB 7F.
        (
            "akai-apc-mini-mk2-rgb",
            vec![
                0xF0, 0x47, 0x7F, 0x4F, 0x24, 0x00, 0x08, 11, 11, 0, 0, 1, 0x7F, 0, 0, 0xF7,
            ],
        ),
        (
            "novation-launchpad-x",
            vec![
                0xF0, 0x00, 0x20, 0x29, 0x02, 0x0C, 0x03, 0x03, 11, 0, 127, 0, 0xF7,
            ],
        ),
    ];
    for (name, bytes) in expected {
        let p = profiles
            .get(*name)
            .unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(
            p.render(&note, WidgetState::Active, green, true).as_ref(),
            Some(bytes),
            "{name}"
        );
    }
}

/// The downloaded QLC+ profile of the Akai APC mini mk2: a green pad that is
/// on goes out on MIDI channel 6 (100% brightness) with the green color value.
#[test]
fn downloaded_apc_mini_mk2_profile() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles/qlcplus");
    if !dir.join("LICENSE").exists() {
        eprintln!(
            "SKIPPED: profiles/qlcplus not downloaded (run scripts/update-qlcplus-fixtures.sh)"
        );
        return;
    }
    let profiles = load_qxi_profiles(&dir);
    assert!(!profiles.is_empty(), "no QLC+ profile with feedback loaded");
    let p = profiles.get("Akai-APCMini-mk2").unwrap();
    assert_eq!(p.default_active, Some(6));
    assert!(p.behaviors.iter().any(|b| b.label.contains("Pulsing")));
    let note = InputMessage::MidiNote {
        channel: 0,
        note: 11,
    };
    let on = p
        .render(&note, WidgetState::Active, Rgb8::new(0, 255, 0), true)
        .unwrap();
    // 21 is green on the APC mini mk2 (the .qxi lists 42: QLC+ doubles values).
    assert_eq!(on, vec![0x96, 11, 21]);
    let red = p
        .render(&note, WidgetState::Active, Rgb8::new(255, 0, 0), true)
        .unwrap();
    assert_eq!(red, vec![0x96, 11, 5]); // 5 is red on the APC mini mk2
                                        // The Drum button (note 117) has a single-color LED: on is plain value 1.
    let drum = InputMessage::MidiNote {
        channel: 0,
        note: 117,
    };
    assert_eq!(
        p.render(&drum, WidgetState::Active, Rgb8::new(0, 255, 0), true),
        Some(vec![0x90, 117, 1])
    );
    assert_eq!(
        p.render(&drum, WidgetState::Inactive, Rgb8::new(0, 255, 0), true),
        Some(vec![0x90, 117, 0])
    );
    let off = p
        .render(&note, WidgetState::Inactive, Rgb8::new(0, 255, 0), true)
        .unwrap();
    assert_eq!(off, vec![0x90, 11, 0]);
}

#[test]
fn shipped_profiles_survive_a_toml_round_trip() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles/controllers");
    for (id, p) in load_profiles(&dir) {
        let text = p.to_toml().unwrap();
        let back = ControllerProfile::from_toml(&text).unwrap();
        assert_eq!(back, p, "{id}\n{text}");
    }
}

#[test]
fn shipped_profiles_say_where_they_come_from() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles/controllers");
    for (id, p) in load_profiles(&dir) {
        assert!(p.source.is_some(), "{id} has no source");
    }
}

/// The round buttons of the APC mini mk2 have a plain LED: note on, 1 lights it
/// and 0 turns it off (manual, "Single LED UI Buttons").
#[test]
fn apc_mini_mk2_round_buttons_are_plain_leds() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles/controllers");
    let p = &load_profiles(&dir)["akai-apc-mini-mk2-rgb"];
    let green = Rgb8::new(0, 255, 0);
    for note in (0x64..=0x6B).chain(0x70..=0x77) {
        let m = InputMessage::MidiNote { channel: 0, note };
        assert_eq!(
            p.render(&m, WidgetState::Active, green, true),
            Some(vec![0x90, note, 1])
        );
        assert_eq!(
            p.render(&m, WidgetState::Inactive, green, true),
            Some(vec![0x90, note, 0])
        );
    }
    // 8-bit colors: orange (255, 128, 0) is R 01 7F, G 01 00, B 00 00.
    let pad = InputMessage::MidiNote {
        channel: 0,
        note: 63,
    };
    assert_eq!(
        p.render(&pad, WidgetState::Active, Rgb8::new(255, 128, 0), true),
        Some(vec![
            0xF0, 0x47, 0x7F, 0x4F, 0x24, 0x00, 0x08, 63, 63, 1, 0x7F, 1, 0, 0, 0, 0xF7
        ])
    );
}
