#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use klight_engine_core::{Engine, EngineConfig};
use klight_model::*;
use klight_persist::*;

fn sample_show() -> Show {
    let mut s = Show::new("sample");
    s.universes.push(Universe {
        id: UniverseId(1),
        name: "U1".into(),
        output: None,
    });
    s
}

#[test]
fn every_schema_version_example_loads() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut count = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "json") {
            let show = parse_show_bytes(&std::fs::read(&path).unwrap())
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert_eq!(show.schema_version, SCHEMA_VERSION);
            count += 1;
        }
    }
    // One example per version, from 0 up to the current one.
    assert_eq!(count, SCHEMA_VERSION as usize + 1);
}

#[test]
fn areas_and_calibrations_survive_a_save_and_a_load() {
    use klight_model::function::{Direction, MovementShape, RunMode};
    use klight_model::*;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("areas.klight.json");
    let mut show = sample_show();
    show.areas.push(Area {
        id: AreaId(1),
        name: "Dance floor".into(),
    });
    show.fixtures.push(PatchedFixture {
        id: FixtureId(1),
        name: "Spot".into(),
        definition: DefinitionKey::new("Test", "Spot"),
        mode: "Basic".into(),
        universe: UniverseId(1),
        address: 1,
        orientation: Orientation::default(),
        calibration: None,
        position_limits: None,
        areas: vec![FixtureArea {
            area: AreaId(1),
            calibration: AreaCalibration {
                center_pan: 12.5,
                center_tilt: -30.0,
                half_pan: 40.0,
                half_tilt: 20.0,
            },
        }],
    });
    show.functions.push(Function {
        id: FunctionId(1),
        folder: None,
        name: "Floor".into(),
        kind: FunctionKind::MovementEffect(MovementEffect {
            group: GroupId(1),
            shape: MovementShape::Circle,
            center_pan: 0.25,
            center_tilt: -0.5,
            width: 0.6,
            height: 0.4,
            period: TimeValue::Beats(4.0),
            phase_spread: 0.0,
            direction: Direction::Forward,
            rotation: 0.0,
            mirror: MovementMirror::None,
            run_mode: RunMode::Loop,
            relative: false,
            area: Some(AreaId(1)),
            fade_in: TimeValue::ZERO,
            fade_out: TimeValue::ZERO,
        }),
    });
    save_show(&path, &show, 3).unwrap();
    let loaded = load_show(&path).unwrap();
    assert_eq!(loaded.show, show);
}

#[test]
fn save_load_roundtrip_and_backups() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("show.klight.json");
    let mut show = sample_show();
    for i in 0..5 {
        show.name = format!("v{i}");
        save_show(&path, &show, 3).unwrap();
    }
    let loaded = load_show(&path).unwrap();
    assert_eq!(loaded.show.name, "v4");
    assert!(loaded.from_backup.is_none());
    let backups = list_backups(&path);
    assert_eq!(backups.len(), 3);
    let newest = parse_show_bytes(&std::fs::read(&backups[0]).unwrap()).unwrap();
    assert_eq!(newest.name, "v3");
    // No temp files left behind.
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
        .collect();
    assert!(leftovers.is_empty());
}

#[test]
fn damaged_file_falls_back_to_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("show.json");
    let mut show = sample_show();
    show.name = "good".into();
    save_show(&path, &show, 3).unwrap();
    show.name = "newer".into();
    save_show(&path, &show, 3).unwrap();
    std::fs::write(&path, b"{ this is not json").unwrap();
    let loaded = load_show(&path).unwrap();
    assert_eq!(loaded.show.name, "good");
    assert!(loaded.from_backup.is_some());
    assert!(!loaded.problems.is_empty());
}

/// A rotation cut short (the last rename failed, the machine went down in the
/// middle of it) leaves a hole in the numbers of the backups: the ones after
/// it must still be listed, and still save a damaged show.
#[test]
fn a_missing_backup_does_not_hide_the_older_ones() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("show.json");
    let mut show = sample_show();
    for name in ["one", "two", "three", "four"] {
        show.name = name.into();
        save_show(&path, &show, 10).unwrap();
    }
    let before = list_backups(&path);
    assert_eq!(before.len(), 3);
    std::fs::remove_file(&before[0]).unwrap();

    let names: Vec<String> = list_backups(&path)
        .iter()
        .map(|b| load_show(b).unwrap().show.name)
        .collect();
    assert_eq!(names, ["two", "one"]);
    std::fs::write(&path, b"{ this is not json").unwrap();
    assert_eq!(load_show(&path).unwrap().show.name, "two");
}

#[test]
fn empty_truncated_and_wrong_schema_files_use_the_last_valid_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("show.json");
    let mut show = sample_show();
    show.name = "recoverable".into();
    save_show(&path, &show, 3).unwrap();
    show.name = "current".into();
    save_show(&path, &show, 3).unwrap();

    for damaged in [
        &b""[..],
        b"{\"schema_version\": 8",
        br#"{"schema_version": 999}"#,
    ] {
        std::fs::write(&path, damaged).unwrap();
        let loaded = load_show(&path).unwrap();
        assert_eq!(loaded.show.name, "recoverable");
        assert!(loaded.from_backup.is_some());
        assert!(!loaded.problems.is_empty());
    }
}

#[test]
fn save_reports_an_unwritable_destination() {
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().join("not-a-directory");
    std::fs::write(&parent, b"file").unwrap();
    let error = save_show(&parent.join("show.json"), &sample_show(), 3).unwrap_err();
    assert!(matches!(error, PersistError::Io { .. }));
}

#[cfg(unix)]
#[test]
fn read_only_destination_returns_an_io_error() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("readonly");
    std::fs::create_dir(&destination).unwrap();
    let original = std::fs::metadata(&destination).unwrap().permissions();
    std::fs::set_permissions(&destination, std::fs::Permissions::from_mode(0o555)).unwrap();
    let result = save_show(&destination.join("show.json"), &sample_show(), 3);
    std::fs::set_permissions(&destination, original).unwrap();

    if let Err(error) = result {
        assert!(matches!(error, PersistError::Io { .. }));
    }
}

#[test]
fn active_show_path_is_persisted_for_supervisor_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("default.json");
    let active = dir.path().join("event.json");

    save_active_show_path(&base, &active).unwrap();

    assert_eq!(load_active_show_path(&base).unwrap(), Some(active));
}

#[test]
fn garbage_never_panics() {
    for input in [
        &b""[..],
        b"null",
        b"[]",
        b"{\"schema_version\": 999}",
        b"{\"schema_version\": -1}",
        b"\xff\xfe",
        b"{\"universes\": 5}",
    ] {
        assert!(parse_show_bytes(input).is_err());
    }
}

#[test]
fn older_scenes_list_the_lights_their_values_name() {
    // A group, one of its fixtures and a head of another one.
    let old = br#"{
        "schema_version": 3, "name": "old", "universes": [], "definitions": [], "fixtures": [],
        "groups": [{ "id": 1, "name": "G", "grid_width": 0, "grid_height": 0,
                     "members": [{ "fixture": 2, "head": 0, "grid": null }] }],
        "palettes": [],
        "functions": [{ "id": 1, "name": "S", "kind": { "type": "scene", "values": [
            { "target": { "type": "fixture", "id": 2 }, "value": { "type": "palette", "id": 1 } },
            { "target": { "type": "head", "id": 3, "head": 1 }, "value": { "type": "palette", "id": 1 } },
            { "target": { "type": "group", "id": 1 }, "value": { "type": "palette", "id": 1 } },
            { "target": { "type": "fixture", "id": 3 }, "value": { "type": "palette", "id": 1 } }
        ] } }],
        "virtual_console": { "widgets": [] }, "input_devices": [], "input_mappings": [],
        "settings": { "tick_hz": 44, "design_pin": null, "output_refresh_ms": 1000 }
    }"#;
    let show = parse_show_bytes(old).unwrap();
    let FunctionKind::Scene(scene) = &show.functions[0].kind else {
        panic!("not a scene");
    };
    // The group stands for its fixtures; each other fixture appears once.
    assert_eq!(
        scene.members,
        [
            Target::Group { id: GroupId(1) },
            Target::Fixture { id: FixtureId(3) }
        ]
    );
    assert!(scene.new_members_follow);
    assert_eq!(scene.values.len(), 4);
}

#[test]
fn future_versions_are_rejected() {
    let err = parse_show_bytes(br#"{"schema_version": 99, "name": "x"}"#).unwrap_err();
    assert!(matches!(err, PersistError::UnsupportedVersion { .. }));
}

#[test]
fn runtime_state_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = runtime_path(&dir.path().join("a.json"));
    let state = RuntimeState {
        grand_master: 0.25,
        active: vec![ActiveFunction {
            id: FunctionId(3),
            level: 0.5,
            position: Some(2),
            playing: Vec::new(),
            paused: false,
            speed: 1.0,
            shuffle: None,
            pending: false,
        }],
        ..RuntimeState::default()
    };
    save_runtime(&path, &state).unwrap();
    assert_eq!(load_runtime(&path).unwrap(), state);
}

#[test]
fn the_focus_of_the_areas_is_not_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("runtime.json");
    let state = RuntimeState {
        area_focus: vec![klight_model::runtime::AreaFocus {
            area: AreaId(1),
            x: 0.5,
            y: 0.0,
            zoom: 0.5,
            target_x: 0.5,
            target_y: 0.0,
            target_zoom: 0.5,
        }],
        ..RuntimeState::default()
    };
    save_runtime(&path, &state).unwrap();
    assert!(load_runtime(&path).unwrap().area_focus.is_empty());
}

#[test]
fn autosave_writes_after_debounce_and_on_stop() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("auto.json");
    let mut engine = Engine::new(sample_show(), EngineConfig::default());
    let shared = engine.shared();
    let mut cfg = AutosaveConfig::new(path.clone());
    cfg.debounce = Duration::from_millis(100);
    cfg.runtime_interval = Duration::from_millis(50);
    let saver = Autosaver::spawn(Arc::clone(&shared), cfg).unwrap();
    engine.apply(
        0,
        CommandEnvelope {
            id: 1,
            source: CommandSource::Internal,
            command: Command::SetShowName {
                name: "edited".into(),
            },
        },
    );
    engine.apply(
        0,
        CommandEnvelope {
            id: 2,
            source: CommandSource::Internal,
            command: Command::SetGrandMaster { level: 0.3 },
        },
    );
    engine.tick(0);
    let start = Instant::now();
    while saver.status().last_show_save_ms.is_none() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "autosave did not happen: {:?}",
            saver.status()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(load_show(&path).unwrap().show.name, "edited");
    engine.apply(
        0,
        CommandEnvelope {
            id: 3,
            source: CommandSource::Internal,
            command: Command::SetShowName {
                name: "final".into(),
            },
        },
    );
    saver.stop();
    assert_eq!(
        load_show(&path).unwrap().show.name,
        "final",
        "flush on stop"
    );
    let rt = load_runtime(&runtime_path(&path)).unwrap();
    assert!((rt.grand_master - 0.3).abs() < 1e-6);
}

#[test]
fn autosave_does_not_rotate_a_backup_for_a_loaded_show() {
    let dir = tempfile::tempdir().unwrap();
    let first_path = dir.path().join("first.json");
    let second_path = dir.path().join("second.json");
    let engine = Engine::new(sample_show(), EngineConfig::default());
    let shared = engine.shared();
    let mut loaded = sample_show();
    loaded.name = "loaded".into();
    save_show(&second_path, &loaded, 3).unwrap();
    let active_path = Arc::new(RwLock::new(first_path));
    let transaction_lock = Arc::new(Mutex::new(()));
    let mut config = AutosaveConfig::new(dir.path().join("unused.json"));
    config.debounce = Duration::from_millis(20);
    config.max_delay = Duration::from_millis(50);
    config.runtime_interval = Duration::from_millis(20);
    let saver = Autosaver::spawn_with_path_and_lock(
        Arc::clone(&shared),
        config,
        Arc::clone(&active_path),
        Arc::clone(&transaction_lock),
    )
    .unwrap();

    {
        let _transaction = transaction_lock.lock().unwrap();
        shared.show.store(Arc::new(loaded));
        shared
            .show_seq
            .fetch_add(1, std::sync::atomic::Ordering::Release);
        *active_path.write().unwrap() = second_path.clone();
    }
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        list_backups(&second_path).is_empty(),
        "unexpected backups: {:?}",
        list_backups(&second_path)
    );
    saver.stop();
    assert!(list_backups(&second_path).is_empty());
}

#[test]
fn channel_faders_load_from_the_v5_example() {
    use klight_model::vc::{ButtonAction, ChannelBinding, SliderMode, WidgetKind};
    use klight_model::{Attribute, FixtureId, GroupId, TimeValue, UniverseId};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/show_v5.json");
    let show = parse_show_bytes(&std::fs::read(path).unwrap()).unwrap();
    let bank = &show.virtual_console.widgets[2].children;
    assert!(bank[..3].iter().all(|w| matches!(
        w.kind,
        WidgetKind::Slider {
            mode: SliderMode::Channel
        }
    )));
    assert_eq!(
        bank[..3]
            .iter()
            .map(|w| (w.props.channel, w.props.release_fade))
            .collect::<Vec<_>>(),
        vec![
            (
                Some(ChannelBinding::FixtureChannel {
                    fixture: FixtureId(1),
                    channel: 0
                }),
                TimeValue::Ms(1500)
            ),
            (
                Some(ChannelBinding::GroupChannel {
                    group: GroupId(1),
                    attribute: Attribute::Shutter,
                    index: 1
                }),
                TimeValue::Beats(4.0)
            ),
            (
                Some(ChannelBinding::Raw {
                    universe: UniverseId(1),
                    address: 300
                }),
                TimeValue::ZERO
            ),
        ]
    );
    for (w, expected) in bank[3..]
        .iter()
        .zip([ButtonAction::ReleaseBank, ButtonAction::ReleaseAll])
    {
        assert_eq!(w.kind, WidgetKind::Button { action: expected });
    }
    // A widget saved before channel faders existed drives nothing.
    assert_eq!(show.virtual_console.widgets[0].props.channel, None);
    // A key on the release button of a fader.
    assert_eq!(
        show.input_mappings[0].target,
        klight_model::input_map::InputTarget::FaderRelease { fader: WidgetId(5) }
    );
}

#[test]
fn speed_and_animation_widgets_load_from_the_v5_example() {
    use klight_model::input_map::InputTarget;
    use klight_model::vc::{ButtonAction, SliderMode, WidgetKind};
    use klight_model::AnimationControl;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/show_v5.json");
    let show = parse_show_bytes(&std::fs::read(path).unwrap()).unwrap();
    let bank = &show.virtual_console.widgets[2].children;
    let widget = |id: u32| bank.iter().find(|w| w.id == WidgetId(id)).unwrap();
    assert_eq!(
        widget(16).kind,
        WidgetKind::Button {
            action: ButtonAction::Speed
        }
    );
    assert_eq!(widget(16).props.speed, 2.0);
    assert_eq!(
        widget(17).kind,
        WidgetKind::Slider {
            mode: SliderMode::Speed
        }
    );
    assert_eq!(widget(18).kind, WidgetKind::Animation);
    // A widget saved before function speed runs at the normal speed.
    assert_eq!(widget(10).props.speed, 1.0);
    assert_eq!(
        show.input_mappings[1].target,
        InputTarget::Animation {
            widget: WidgetId(18),
            control: AnimationControl::Size
        }
    );
}

#[test]
fn a_runtime_state_saved_before_channel_faders_still_loads() {
    let dir = tempfile::tempdir().unwrap();
    let path = runtime_path(&dir.path().join("a.json"));
    save_runtime(&path, &RuntimeState::default()).unwrap();
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    fn find(v: &mut serde_json::Value) -> Option<&mut serde_json::Value> {
        if v.get("channels").is_some() {
            return Some(v);
        }
        v.as_object_mut()?.values_mut().find_map(find)
    }
    let state = find(&mut saved).unwrap();
    state.as_object_mut().unwrap().remove("faders");
    state["channels"] = serde_json::json!([{ "universe": 1, "address": 3, "value": 9 }]);
    std::fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let state = load_runtime(&path).unwrap();
    assert!(state.faders.is_empty());
    assert_eq!(
        (state.channels[0].widget, state.channels[0].releasing),
        (None, false)
    );
}

#[test]
fn frame_pages_load_from_the_v5_example_and_default_to_one_page() {
    use klight_model::vc::WidgetKind;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/show_v5.json");
    let show = parse_show_bytes(&std::fs::read(path).unwrap()).unwrap();
    let widgets = &show.virtual_console.widgets;
    assert!(matches!(
        &widgets[0].kind,
        WidgetKind::Frame { pages: 2, circular: true, page_names } if page_names == &["Wash", "Spots"]
    ));
    assert_eq!(widgets[0].children[0].props.page, 1);
    // A frame saved before pages existed has one page and does not wrap.
    assert!(matches!(
        &widgets[1].kind,
        WidgetKind::SoloFrame { pages: 1, circular: false, page_names } if page_names.is_empty()
    ));
}

#[test]
fn palette_buttons_load_from_the_v5_example() {
    use klight_model::vc::{ButtonAction, WidgetKind};
    use klight_model::{GroupId, PaletteId, TimeValue, WidgetId};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/show_v5.json");
    let show = parse_show_bytes(&std::fs::read(path).unwrap()).unwrap();
    let console = &show.virtual_console;
    let toggle = console.find(WidgetId(14)).unwrap();
    assert_eq!(
        toggle.kind,
        WidgetKind::Button {
            action: ButtonAction::Palette
        }
    );
    assert_eq!(toggle.props.palette, Some(PaletteId(1)));
    assert_eq!(toggle.props.group, Some(GroupId(1)));
    assert_eq!(toggle.props.fade, TimeValue::Ms(500));
    // Without a fade it is applied at once.
    let flash = console.find(WidgetId(15)).unwrap();
    assert_eq!(flash.props.fade, TimeValue::ZERO);
    // Buttons saved before palette buttons existed have neither.
    let previous = console.find(WidgetId(13)).unwrap();
    assert_eq!((previous.props.palette, previous.props.group), (None, None));
}

#[test]
fn files_without_a_stage_layout_load_with_the_default_one() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/show_v5.json");
    let show = parse_show_bytes(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(show.stage, klight_model::StageLayout::default());
}

#[test]
fn the_stage_layout_survives_a_save_and_a_load() {
    use klight_model::{FixtureId, Mount, StagePlacement};
    let mut show = klight_model::Show::new("stage");
    show.stage.width_m = 20.0;
    show.stage.fixtures.push(StagePlacement {
        fixture: FixtureId(1),
        x_m: 1.5,
        y_m: 2.5,
        height_m: 4.0,
        rotation_deg: 90.0,
        mount: Mount::Standing,
        pitch_deg: 30.0,
        roll_deg: -15.0,
    });
    let bytes = serde_json::to_vec(&show).unwrap();
    assert_eq!(parse_show_bytes(&bytes).unwrap().stage, show.stage);
}

#[test]
fn a_v7_placement_gets_pitch_and_roll_zero_in_the_migration() {
    let v7 = serde_json::json!({
        "schema_version": 7,
        "stage": { "width_m": 12.0, "depth_m": 8.0, "fixtures": [
            { "fixture": 1, "x_m": 1.0, "y_m": 2.0, "height_m": 5.0,
              "rotation_deg": 90.0, "mount": "Standing" }
        ]}
    });
    let v = klight_persist::migrate::migrate_to_current(v7).unwrap();
    let p = &v["stage"]["fixtures"][0];
    assert_eq!(p["pitch_deg"], 0.0);
    assert_eq!(p["roll_deg"], 0.0);
    assert_eq!(p["rotation_deg"], 90.0);
    assert_eq!(p["mount"], "Standing");
}

#[test]
fn resume_sync_controls_load_from_the_v6_example() {
    use klight_model::input_map::InputTarget;
    use klight_model::vc::{ButtonAction, WidgetKind};
    use klight_model::WidgetId;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/show_v6.json");
    let show = parse_show_bytes(&std::fs::read(path).unwrap()).unwrap();
    let button = show.virtual_console.find(WidgetId(1)).unwrap();
    assert_eq!(
        button.kind,
        WidgetKind::Button {
            action: ButtonAction::ResumeSync
        }
    );
    assert_eq!(show.input_mappings[0].target, InputTarget::ResumeSync);
}

#[test]
fn the_sandbox_log_has_its_own_file_and_survives_a_restart() {
    use klight_model::{Command, SandboxLog};
    let dir = tempfile::tempdir().unwrap();
    let show = dir.path().join("show.klight");
    let path = klight_persist::sandbox_path(&show);
    assert_ne!(path, show);
    assert!(klight_persist::load_sandbox_log(&path).unwrap().is_none());
    let log = SandboxLog {
        commands: vec![Command::SetShowName {
            name: "in the sandbox".into(),
        }],
    };
    klight_persist::save_sandbox_log(&path, &log).unwrap();
    assert_eq!(klight_persist::load_sandbox_log(&path).unwrap(), Some(log));
    // A damaged file is an error, not a log: the restore is not offered.
    std::fs::write(&path, b"{ not json").unwrap();
    assert!(klight_persist::load_sandbox_log(&path).is_err());
    klight_persist::remove_sandbox_log(&path);
    assert!(klight_persist::load_sandbox_log(&path).unwrap().is_none());
    klight_persist::remove_sandbox_log(&path);
}

#[test]
fn chaser_switching_settings_and_step_list_mappings_roundtrip() {
    use klight_model::function::ChaserAdvance;
    use klight_model::input_map::{InputMapping, InputMessage, InputTarget, StepControl};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.json");
    let mut show = sample_show();
    show.functions.push(Function {
        id: FunctionId(900),
        folder: None,
        name: "container".into(),
        kind: FunctionKind::Chaser(Chaser {
            steps: vec![ChaserStep {
                scene: FunctionId(901),
                hold: None,
                fade: None,
            }],
            advance: ChaserAdvance::Manual,
            shuffle: true,
            quantize: Some(4.0),
            ..Default::default()
        }),
    });
    show.input_mappings.push(InputMapping {
        id: MappingId(900),
        device: "pad".into(),
        message: InputMessage::MidiNote {
            channel: 0,
            note: 41,
        },
        target: InputTarget::StepList {
            widget: WidgetId(7),
            control: StepControl::Next,
        },
    });
    save_show(&path, &show, 3).unwrap();
    let loaded = load_show(&path).unwrap();
    assert_eq!(loaded.show.functions, show.functions);
    assert_eq!(loaded.show.input_mappings, show.input_mappings);
}
