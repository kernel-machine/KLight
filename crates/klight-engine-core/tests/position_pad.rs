//! Position pads: an XY pad bound to a group (and to no area) sets the pan and
//! tilt of its members directly, on the raw channel layer of the channel
//! faders: taken when moved, released like them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::compile::CompiledShow;
use klight_engine_core::faders::position_pad_groups;
use klight_engine_core::sandbox::Sandbox;
use klight_engine_core::Engine;
use klight_model::fixture_def::FixtureDefinition;
use klight_model::vc::{ButtonAction, VirtualConsole, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const PAD: WidgetId = WidgetId(1);
const RELEASE_ALL: WidgetId = WidgetId(2);

fn pad(group: Option<GroupId>) -> Widget {
    Widget {
        id: PAD,
        kind: WidgetKind::XyPad,
        props: WidgetProps {
            group,
            ..WidgetProps::default()
        },
        function: None,
        children: Vec::new(),
    }
}

fn release_all() -> Widget {
    Widget {
        id: RELEASE_ALL,
        kind: WidgetKind::Button {
            action: ButtonAction::ReleaseAll,
        },
        props: WidgetProps::default(),
        function: None,
        children: Vec::new(),
    }
}

fn engine_with(group: Option<GroupId>) -> Engine {
    let mut e = engine(test_show());
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![pad(group), release_all()],
            },
        },
    );
    e.tick(0);
    e
}

fn word(e: &Engine, address: usize) -> u16 {
    u16::from(dmx(e, address)) << 8 | u16::from(dmx(e, address + 1))
}

fn at(e: &mut Engine, now: u64, x: f32, y: f32) {
    ok(e, now, Command::WidgetSetPosition { id: PAD, x, y });
    e.tick(now);
}

fn taken(e: &Engine) -> bool {
    e.snapshot()
        .state
        .faders
        .iter()
        .any(|f| f.widget == PAD && f.taken)
}

/// Pan and tilt of spot 1 (addresses 40 and 42) and spot 2 (60 and 62).
fn heads(e: &Engine) -> [u16; 4] {
    [word(e, 40), word(e, 42), word(e, 60), word(e, 62)]
}

#[test]
fn a_position_pad_takes_nothing_until_it_is_moved() {
    let e = engine_with(Some(G_SPOTS));
    assert!(!taken(&e));
    assert_eq!(heads(&e), [0; 4]);
}

#[test]
fn moving_the_pad_sets_pan_and_tilt_of_every_member() {
    let mut e = engine_with(Some(G_SPOTS));
    at(&mut e, 10, 1.0, 0.0);
    assert!(taken(&e));
    assert_eq!(heads(&e), [65535, 0, 65535, 0]);
    at(&mut e, 20, 0.0, 1.0);
    assert_eq!(heads(&e), [0, 65535, 0, 65535]);
    at(&mut e, 30, 0.5, 0.25);
    for (got, want) in heads(&e).into_iter().zip([32768, 16384, 32768, 16384]) {
        assert!(got.abs_diff(want) <= 1, "{got} vs {want}");
    }
}

#[test]
fn releasing_gives_pan_and_tilt_back_to_the_layers_below() {
    let mut e = engine_with(Some(G_SPOTS));
    let position = AttributeValue::Position {
        pan: 30.0,
        tilt: -10.0,
    };
    let function = scene(90, vec![explicit(group(G_SPOTS), position)], 0);
    let id = function.id;
    ok(&mut e, 0, Command::SetFunction { function });
    ok(&mut e, 0, Command::StartFunction { id });
    e.tick(5);
    let below = heads(&e);
    at(&mut e, 10, 1.0, 1.0);
    assert_ne!(heads(&e), below);
    ok(&mut e, 20, Command::WidgetPress { id: RELEASE_ALL });
    e.tick(20);
    assert!(!taken(&e));
    assert_eq!(heads(&e), below);
}

#[test]
fn releasing_with_nothing_below_leaves_the_lights_where_they_are() {
    let mut e = engine_with(Some(G_SPOTS));
    at(&mut e, 10, 1.0, 1.0);
    ok(&mut e, 20, Command::WidgetPress { id: RELEASE_ALL });
    e.tick(20);
    e.tick(30);
    assert!(!taken(&e));
    assert_eq!(heads(&e), [65535; 4]);
}

#[test]
fn a_pad_bound_to_nothing_refuses_to_move() {
    let mut e = engine_with(None);
    err(
        &mut e,
        10,
        Command::WidgetSetPosition {
            id: PAD,
            x: 0.5,
            y: 0.5,
        },
    );
    assert!(!taken(&e));
}

#[test]
fn a_group_without_pan_and_tilt_leaves_the_pad_driving_nothing() {
    let mut e = engine_with(Some(G_DIMMERS));
    assert!(e
        .compiled()
        .warnings
        .iter()
        .any(|w| w.contains("console fader 1")));
    err(
        &mut e,
        10,
        Command::WidgetSetPosition {
            id: PAD,
            x: 0.5,
            y: 0.5,
        },
    );
}

fn pad_state(e: &Engine) -> (f32, f32) {
    let f = e
        .snapshot()
        .state
        .faders
        .into_iter()
        .find(|f| f.widget == PAD)
        .unwrap();
    (f.level, f.tilt)
}

#[test]
fn the_core_publishes_where_the_pad_is() {
    let mut e = engine_with(Some(G_SPOTS));
    at(&mut e, 10, 0.25, 0.75);
    assert_eq!(pad_state(&e), (0.25, 0.75));
}

#[test]
fn a_restart_restores_pan_tilt_and_where_the_pad_is() {
    let mut e = engine_with(Some(G_SPOTS));
    at(&mut e, 10, 1.0, 0.25);
    let saved = e.snapshot().state;

    let mut restarted = engine(e.show().as_ref().clone());
    assert_eq!(restarted.restore(0, &saved), Vec::<String>::new());
    restarted.tick(0);
    assert!(taken(&restarted));
    assert_eq!(heads(&restarted), heads(&e));
    assert_eq!(pad_state(&restarted), (1.0, 0.25));
    // Released, the lights stay there.
    ok(&mut restarted, 0, Command::WidgetPress { id: RELEASE_ALL });
    restarted.tick(0);
    assert!(!taken(&restarted));
    assert_eq!(heads(&restarted), heads(&e));
}

fn sandbox_ok(sb: &mut Sandbox, live: &Engine, command: Command) {
    let r = sb.apply(
        0,
        &live.runtime_state(),
        CommandEnvelope {
            id: 1,
            source: CommandSource::LocalUi,
            command: command.clone(),
        },
    );
    assert!(r.result.is_ok(), "{command:?}: {:?}", r.result);
}

#[test]
fn the_sandbox_follows_pan_and_tilt_of_a_pad_of_the_live() {
    let mut e = engine_with(Some(G_SPOTS));
    at(&mut e, 10, 0.25, 0.75);
    let mut sb = Sandbox::open(&e, 10);
    sandbox_ok(&mut sb, &e, Command::ReleaseWidgetChannels { widget: PAD });
    sb.tick(20);
    assert!(!taken(sb.engine()));
    sandbox_ok(&mut sb, &e, Command::SandboxFollowLive { item: None });
    sb.tick(30);
    assert!(taken(sb.engine()));
    assert_eq!(heads(sb.engine()), heads(&e));
    assert_eq!(pad_state(sb.engine()), (0.25, 0.75));
}

/// A light that only tilts, patched at 201: in the spots' group it changes the
/// tilt a pad drives and leaves its pan alone.
fn tilting_light() -> (FixtureDefinition, PatchedFixture) {
    let mut d = def(SPOT);
    d.model = "Tilt only".into();
    for m in &mut d.modes {
        m.channels = vec![2, 3];
    }
    let fixture = PatchedFixture {
        id: FixtureId(50),
        name: "Tilter".into(),
        definition: d.key(),
        mode: "Extended".into(),
        universe: U1,
        address: 201,
        orientation: Orientation::default(),
        calibration: None,
        position_limits: None,
        areas: Vec::new(),
    };
    (d, fixture)
}

#[test]
fn a_commit_that_changes_only_the_tilt_of_a_taken_pad_is_blocked() {
    let mut e = engine_with(Some(G_SPOTS));
    ok(
        &mut e,
        0,
        Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        },
    );
    at(&mut e, 10, 1.0, 1.0);
    let before = e.show().clone();
    let stage = heads(&e);

    let (definition, fixture) = tilting_light();
    let mut group = e.show().group(G_SPOTS).unwrap().clone();
    group.members.push(GroupMember {
        fixture: fixture.id,
        head: 0,
        grid: None,
    });
    let r = e.apply(
        20,
        CommandEnvelope {
            id: 9,
            source: CommandSource::Internal,
            command: Command::CommitSandbox {
                commands: vec![
                    Command::ImportDefinition {
                        definition: Box::new(definition),
                    },
                    Command::PatchFixture {
                        fixture,
                        force: false,
                    },
                    Command::SetGroup { group },
                ],
            },
        },
    );
    assert!(
        matches!(&r.result, Err(CommandError::SandboxBlocked { functions }) if functions.iter().any(|f| f.contains('1'))),
        "{:?}",
        r.result
    );
    assert_eq!(e.show(), &before);
    e.tick(20);
    assert_eq!(heads(&e), stage, "the stage did not change");
}

#[test]
fn only_groups_with_pan_and_tilt_can_drive_a_pad() {
    let show = test_show();
    let compiled = CompiledShow::build(&show);
    assert_eq!(position_pad_groups(&show, &compiled), vec![G_SPOTS]);
}

#[test]
fn removing_the_group_unbinds_the_pad_and_frees_its_channels() {
    let mut e = engine_with(Some(G_SPOTS));
    at(&mut e, 10, 1.0, 1.0);
    ok(&mut e, 20, Command::RemoveGroup { id: G_SPOTS });
    e.tick(20);
    assert!(!taken(&e));
    // Free: a scene moves them.
    let position = AttributeValue::Position {
        pan: 0.0,
        tilt: 0.0,
    };
    let function = scene(90, vec![explicit(fixture(SPOT1), position)], 0);
    let id = function.id;
    ok(&mut e, 30, Command::SetFunction { function });
    ok(&mut e, 30, Command::StartFunction { id });
    e.tick(40);
    assert!(heads(&e)[0].abs_diff(32768) <= 1);
}
