//! `check_definition`, the editing helpers and the user definition file.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use klight_fixtures::*;
use klight_model::*;

fn cap(min: u8, max: u8, kind: CapabilityKind) -> Capability {
    Capability {
        min,
        max,
        name: format!("{min}-{max}"),
        kind,
    }
}

fn ch(name: &str, attribute: Attribute) -> ChannelDef {
    ChannelDef {
        name: name.into(),
        attribute,
        byte: ChannelByte::Coarse,
        default: 0,
        capabilities: Vec::new(),
    }
}

fn mode(name: &str, channels: &[u16]) -> ModeDef {
    ModeDef {
        name: name.into(),
        channels: channels.to_vec(),
        heads: Vec::new(),
        physical: None,
    }
}

fn good() -> FixtureDefinition {
    FixtureDefinition {
        manufacturer: "Acme".into(),
        model: "Par".into(),
        kind: FixtureKind::ColorChanger,
        channels: vec![
            ch("Red", Attribute::Red),
            ch("Green", Attribute::Green),
            ch("Blue", Attribute::Blue),
        ],
        modes: vec![mode("3ch", &[0, 1, 2])],
        physical: Physical::default(),
    }
}

fn find<'a>(issues: &'a [DefinitionIssue], field: &str) -> Option<&'a DefinitionIssue> {
    issues.iter().find(|i| i.field == field)
}

fn error_at(def: &FixtureDefinition, field: &str) {
    let issues = check_definition(def);
    let issue = find(&issues, field).unwrap_or_else(|| panic!("no issue at {field}: {issues:?}"));
    assert_eq!(issue.severity, IssueSeverity::Error, "{issue:?}");
    assert!(has_errors(&issues));
}

fn warning_at(def: &FixtureDefinition, field: &str) {
    let issues = check_definition(def);
    let issue = find(&issues, field).unwrap_or_else(|| panic!("no issue at {field}: {issues:?}"));
    assert_eq!(issue.severity, IssueSeverity::Warning, "{issue:?}");
    assert!(!has_errors(&issues), "{issues:?}");
}

#[test]
fn a_good_definition_has_no_issue() {
    assert_eq!(check_definition(&good()), Vec::new());
}

#[test]
fn no_channels_or_no_modes() {
    let mut d = good();
    d.channels.clear();
    d.modes.clear();
    error_at(&d, "channels");
    error_at(&d, "modes");
}

#[test]
fn empty_manufacturer_or_model() {
    let mut d = good();
    d.manufacturer = "  ".into();
    d.model = String::new();
    error_at(&d, "manufacturer");
    error_at(&d, "model");
}

#[test]
fn duplicate_channel_names() {
    let mut d = good();
    d.channels[2].name = " Red ".into();
    error_at(&d, "channels[2].name");
}

#[test]
fn mode_index_out_of_range() {
    let mut d = good();
    d.modes[0].channels.push(9);
    error_at(&d, "modes[0].channels[3]");
}

#[test]
fn head_index_out_of_range() {
    let mut d = good();
    d.modes[0].heads.push(HeadDef { channels: vec![7] });
    error_at(&d, "modes[0].heads[0].channels[0]");
}

#[test]
fn channel_twice_in_a_mode() {
    let mut d = good();
    d.modes[0].channels.push(1);
    error_at(&d, "modes[0].channels[3]");
}

#[test]
fn mode_longer_than_a_universe() {
    let mut d = good();
    d.channels = (0..513)
        .map(|i| ch(&format!("c{i}"), Attribute::Other))
        .collect();
    d.modes[0].channels = (0..513).collect();
    error_at(&d, "modes[0].channels");
}

#[test]
fn overlapping_capabilities() {
    let mut d = good();
    d.channels[0].capabilities = vec![
        cap(0, 100, CapabilityKind::Generic),
        cap(100, 255, CapabilityKind::Generic),
    ];
    error_at(&d, "channels[0].capabilities[1]");
}

#[test]
fn inverted_capability_range() {
    let mut d = good();
    d.channels[0].capabilities = vec![cap(50, 10, CapabilityKind::Generic)];
    error_at(&d, "channels[0].capabilities[0]");
}

#[test]
fn fine_channel_needs_its_coarse_channel_in_the_mode() {
    let mut d = good();
    d.channels.push(ChannelDef {
        byte: ChannelByte::Fine,
        ..ch("Red Fine", Attribute::Red)
    });
    d.modes[0].channels.push(3);
    assert!(!has_errors(&check_definition(&d)));
    d.modes.push(mode("fine only", &[3, 1]));
    error_at(&d, "modes[1].channels[0]");
}

#[test]
fn mode_names_are_unique_and_not_empty() {
    let mut d = good();
    d.modes.push(mode("3ch", &[0]));
    d.modes.push(mode("", &[0]));
    error_at(&d, "modes[1].name");
    error_at(&d, "modes[2].name");
}

#[test]
fn capability_gap_is_a_warning() {
    let mut d = good();
    d.channels[0].capabilities = vec![cap(0, 100, CapabilityKind::Generic)];
    warning_at(&d, "channels[0].capabilities");
    d.channels[0].capabilities = vec![cap(0, 255, CapabilityKind::Generic)];
    assert_eq!(check_definition(&d), Vec::new());
}

#[test]
fn pan_tilt_without_degrees_is_a_warning() {
    let mut d = good();
    d.channels.push(ch("Pan", Attribute::Pan));
    d.channels.push(ch("Tilt", Attribute::Tilt));
    d.modes[0].channels.extend([3, 4]);
    warning_at(&d, "physical.pan_max_deg");
    warning_at(&d, "physical.tilt_max_deg");
    d.physical.pan_max_deg = 540.0;
    d.physical.tilt_max_deg = 270.0;
    assert_eq!(check_definition(&d), Vec::new());
}

#[test]
fn color_wheel_slot_without_color_is_a_warning() {
    let mut d = good();
    d.channels.push(ch("Wheel", Attribute::ColorWheel));
    d.channels[3].capabilities = vec![
        cap(0, 127, CapabilityKind::Generic),
        cap(
            128,
            255,
            CapabilityKind::Color {
                color: Rgb8::new(255, 0, 0),
                color2: None,
            },
        ),
    ];
    d.modes[0].channels.push(3);
    warning_at(&d, "channels[3].capabilities[0]");
    // A range that turns the wheel is not a slot.
    d.channels[3].capabilities[0].name = "Rainbow".into();
    assert_eq!(check_definition(&d), Vec::new());
}

#[test]
fn strobe_without_hz_is_a_warning() {
    let mut d = good();
    d.channels.push(ch("Strobe", Attribute::Shutter));
    d.channels[3].capabilities = vec![cap(
        0,
        255,
        CapabilityKind::Strobe {
            hz_min: None,
            hz_max: None,
        },
    )];
    d.modes[0].channels.push(3);
    warning_at(&d, "channels[3].capabilities[0]");
}

#[test]
fn heads_that_miss_color_channels_are_a_warning() {
    let mut d = good();
    d.modes[0].heads = vec![HeadDef { channels: vec![0] }, HeadDef { channels: vec![1] }];
    warning_at(&d, "modes[0].heads");
    d.modes[0].heads = vec![
        HeadDef {
            channels: vec![0, 1, 2],
        },
        HeadDef { channels: vec![] },
    ];
    assert_eq!(check_definition(&d), Vec::new());
}

#[test]
fn fine_channel_is_added_after_its_coarse_and_heads_shift() {
    let mut d = good();
    d.modes[0].heads = vec![
        HeadDef {
            channels: vec![0, 1],
        },
        HeadDef { channels: vec![2] },
    ];
    let fine = add_fine_channel(&mut d, 0, Some(0)).unwrap();
    assert_eq!(fine, 3);
    assert_eq!(d.channels[3].name, "Red Fine");
    assert_eq!(d.channels[3].byte, ChannelByte::Fine);
    assert_eq!(d.modes[0].channels, vec![0, 3, 1, 2]);
    assert_eq!(d.modes[0].heads[0].channels, vec![0, 2, 1]);
    assert_eq!(d.modes[0].heads[1].channels, vec![3]);
    assert!(!has_errors(&check_definition(&d)));
    assert_eq!(
        add_fine_channel(&mut d, 3, None),
        Err(EditError::AlreadyFine)
    );
    assert_eq!(
        add_fine_channel(&mut d, 99, None),
        Err(EditError::NoChannel(99))
    );
}

#[test]
fn repeat_as_heads_makes_a_pixel_bar() {
    let mut d = good();
    d.modes[0].channels.clear();
    repeat_channels_as_heads(&mut d, 0, &[0, 1, 2], 4).unwrap();
    assert_eq!(d.modes[0].channels.len(), 12);
    assert_eq!(d.modes[0].heads.len(), 4);
    assert_eq!(d.modes[0].heads[3].channels, vec![9, 10, 11]);
    assert_eq!(d.channels[3].name, "Red 1");
    assert!(!has_errors(&check_definition(&d)));
    assert_eq!(
        repeat_channels_as_heads(&mut d, 0, &[0], 600),
        Err(EditError::ModeTooLong)
    );
    assert_eq!(
        repeat_channels_as_heads(&mut d, 0, &[], 2),
        Err(EditError::Empty)
    );
}

#[test]
fn every_preset_passes_the_check_on_its_channel() {
    use Attribute::*;
    for attr in [Shutter, ColorWheel, Gobo, Prism, Maintenance] {
        let presets = capability_presets(attr);
        assert!(!presets.is_empty(), "{attr:?}");
        for p in presets {
            let mut d = good();
            let mut c = ch("X", attr);
            c.capabilities = p.capabilities.clone();
            d.channels.push(c);
            d.modes[0].channels.push(3);
            let issues = check_definition(&d);
            assert_eq!(issues, Vec::new(), "{attr:?} / {}", p.id);
        }
    }
    assert!(capability_presets(Attribute::Dimmer).is_empty());
}

#[test]
fn user_file_round_trips_and_rejects_errors() {
    let d = good();
    let text = definition_to_json(&d);
    assert!(text.contains("\"format_version\": 1"));
    let (back, issues) = definition_from_json(&text).unwrap();
    assert_eq!(back, d);
    assert!(issues.is_empty());

    let mut bad = good();
    bad.modes.clear();
    let err = definition_from_json(&definition_to_json(&bad)).unwrap_err();
    assert!(matches!(err, UserFileError::Invalid(_)), "{err}");
    assert!(err.to_string().contains("modes"));

    assert!(matches!(
        definition_from_json("{}"),
        Err(UserFileError::Malformed(_))
    ));
    let future = text.replace("\"format_version\": 1", "\"format_version\": 99");
    assert_eq!(
        definition_from_json(&future),
        Err(UserFileError::Version { found: 99 })
    );
}

#[test]
fn user_ids_are_never_paths() {
    assert_eq!(
        user_definition_id("Chauvet DJ", "SlimPAR Pro Q").as_deref(),
        Some("chauvet-dj-slimpar-pro-q")
    );
    assert_eq!(
        user_definition_id("../..", "/etc/passwd").as_deref(),
        Some("etc-passwd")
    );
    assert_eq!(user_definition_id("---", "").as_deref(), None);
    let long = "a".repeat(200);
    assert_eq!(user_definition_id(&long, "x").unwrap().len(), 64);
    assert!(is_valid_user_id("a-b-1"));
    for bad in ["", "A", "a/b", "..", "a b", &long] {
        assert!(!is_valid_user_id(bad), "{bad}");
    }
}

#[test]
fn qxf_writer_round_trips_a_definition_made_in_the_editor() {
    let mut d = good();
    d.manufacturer = "Acme & <Sons>".into();
    d.model = "Par \"Pro\" 'x'".into();
    d.channels.push(ch("Wheel", Attribute::ColorWheel));
    d.channels[3].default = 7;
    d.channels[3].capabilities = capability_presets(Attribute::ColorWheel)
        .remove(0)
        .capabilities;
    d.channels.push(ch("Strobe", Attribute::Shutter));
    d.channels[4].capabilities = capability_presets(Attribute::Shutter)
        .remove(0)
        .capabilities;
    d.modes[0].channels.extend([3, 4]);
    add_fine_channel(&mut d, 0, Some(0)).unwrap();
    d.physical.pan_max_deg = 540.5;
    d.modes[0].heads = vec![HeadDef {
        channels: vec![0, 1, 2],
    }];
    assert!(!has_errors(&check_definition(&d)));
    let text = write_qxf(&d);
    assert_eq!(parse_qxf(&text).unwrap(), d);
}

#[test]
fn removing_and_moving_channels_keeps_modes_and_heads_consistent() {
    let mut d = good();
    d.modes[0].heads = vec![
        HeadDef {
            channels: vec![0, 2],
        },
        HeadDef { channels: vec![1] },
    ];
    // Move Blue (position 2) to the front: the heads keep their channels.
    move_mode_channel(&mut d, 0, 2, 0).unwrap();
    assert_eq!(d.modes[0].channels, vec![2, 0, 1]);
    assert_eq!(d.modes[0].heads[0].channels, vec![1, 0]);
    assert_eq!(d.modes[0].heads[1].channels, vec![2]);
    assert_eq!(
        move_mode_channel(&mut d, 0, 5, 0),
        Err(EditError::NoPosition(5))
    );

    // Taking Blue out of the mode leaves it in the definition.
    remove_mode_channel(&mut d, 0, 0).unwrap();
    assert_eq!(d.modes[0].channels, vec![0, 1]);
    assert_eq!(d.modes[0].heads[0].channels, vec![0]);
    assert_eq!(d.channels.len(), 3);

    // Removing a channel renumbers the ones after it, in every mode.
    d.modes.push(mode("other", &[2, 1, 0]));
    remove_channel(&mut d, 0).unwrap();
    assert_eq!(
        d.channels
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["Green", "Blue"]
    );
    assert_eq!(d.modes[0].channels, vec![0]);
    assert_eq!(d.modes[0].heads[0].channels, Vec::<u16>::new());
    assert_eq!(d.modes[1].channels, vec![1, 0]);
    assert_eq!(remove_channel(&mut d, 9), Err(EditError::NoChannel(9)));
    assert!(!has_errors(&check_definition(&d)));
}

#[test]
fn a_dimmer_range_outside_a_shutter_channel_is_flagged() {
    let mut d = good();
    d.channels[0].capabilities = vec![cap(0, 255, CapabilityKind::Dimmer { reversed: false })];
    warning_at(&d, "channels[0].capabilities[0]");
    d.channels[0].attribute = Attribute::Dimmer;
    assert_eq!(check_definition(&d), Vec::new());
    let mut c = ch("Shutter / Dimmer", Attribute::Shutter);
    c.capabilities = vec![cap(0, 255, CapabilityKind::Dimmer { reversed: false })];
    let mut d = good();
    d.channels.push(c);
    d.modes[0].channels.push(3);
    assert_eq!(check_definition(&d), Vec::new());
}

#[test]
fn dimmer_ranges_survive_an_export_to_qlcplus() {
    // QLC+ has no preset for them: the name carries the kind and direction.
    let mut d = good();
    let mut c = ch("Shutter", Attribute::Shutter);
    let strobe = CapabilityKind::Strobe {
        hz_min: None,
        hz_max: None,
    };
    let dimmer = |reversed| CapabilityKind::Dimmer { reversed };
    let named = |min, max, name: &str, kind| Capability {
        min,
        max,
        name: name.into(),
        kind,
    };
    c.capabilities = vec![
        named(0, 9, "Closed", CapabilityKind::ShutterClosed),
        named(10, 99, "Dimmer", dimmer(true)),
        named(100, 149, "Fade", dimmer(false)),
        named(150, 199, "Dimmer 0-100%", dimmer(true)),
        named(200, 255, "Strobe", strobe),
    ];
    d.channels.push(c);
    d.modes[0].channels.push(3);
    let back = parse_qxf(&write_qxf(&d)).unwrap();
    let kinds: Vec<_> = back.channels[3]
        .capabilities
        .iter()
        .map(|c| c.kind.clone())
        .collect();
    let expected: Vec<_> = d.channels[3]
        .capabilities
        .iter()
        .map(|c| c.kind.clone())
        .collect();
    assert_eq!(kinds, expected);
}
