//! Shared dimmers (SPEC §7.4): heads whose intensity is a range of a channel
//! that also closes, strobes and opens, such as the shutter of the American
//! DJ Auto Spot 150 ("0–4 blackout, 5–131 dimmer 0–100%, 132–252 strobe,
//! 253–255 open" on one byte) or a "dimmer/strobe" channel; and heads that
//! cannot be dimmed at all.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::function::{Direction, RunMode};
use klight_model::*;

const SHUTTER_SPOT: &str = include_str!("../../../fixtures/Test-Shutter-Dimmer-Spot.qxf");
const MIN_WASH: &str = include_str!("../../../fixtures/Test-Dimmer-Strobe-Wash.qxf");
const DJ_SPOT: &str = include_str!("../../../fixtures/Test-Shutter-Only-Spot.qxf");
const A: FixtureId = FixtureId(1);
/// A wash at 101 shaped after the Chauvet MiN Wash: its "Dimmer/Strobe" channel (101) is
/// 0–7 closed, 8–134 dimmer from 100% to 0%, 135–239 strobe, 240–255 open.
const WASH: FixtureId = FixtureId(3);
const WASH_DIMMER: usize = 101;
const WASH_RED: usize = 102;
/// A spot at 201 whose shutter only opens and strobes.
const DARK: FixtureId = FixtureId(4);
const G_OTHERS: GroupId = GroupId(2);
const B: FixtureId = FixtureId(2);
const G: GroupId = GroupId(1);
const FX: FunctionId = FunctionId(40);
const SCENE: FunctionId = FunctionId(41);
const MS: u64 = 1000;
/// Shutter / Dimmer channels of the two heads (1-based).
const SHUTTER_A: usize = 4;
const SHUTTER_B: usize = 10;
const CLOSED: u8 = 2;
const FULL: u8 = 131;

fn show() -> Show {
    let mut s = Show::new("auto spot");
    s.universes.push(Universe {
        id: U1,
        name: "U1".into(),
        output: None,
    });
    let d = def(SHUTTER_SPOT);
    for (id, address) in [(A, 1), (B, 7)] {
        s.fixtures.push(PatchedFixture {
            id,
            name: format!("Spot {}", id.0),
            definition: d.key(),
            mode: "4 Channel".into(),
            universe: U1,
            address,
            orientation: Orientation::default(),
            calibration: None,
            position_limits: None,
            areas: Vec::new(),
        });
    }
    let (wash, spot) = (def(MIN_WASH), def(DJ_SPOT));
    for (id, d, mode, address) in [
        (WASH, &wash, "4 Channel", 101),
        (DARK, &spot, "3 Channel", 201),
    ] {
        s.fixtures.push(PatchedFixture {
            id,
            name: d.model.clone(),
            definition: d.key(),
            mode: mode.into(),
            universe: U1,
            address,
            orientation: Orientation::default(),
            calibration: None,
            position_limits: None,
            areas: Vec::new(),
        });
    }
    s.definitions = vec![d, wash, spot];
    s.groups.push(FixtureGroup {
        id: G_OTHERS,
        name: "Others".into(),
        members: [WASH, DARK]
            .into_iter()
            .zip(0u16..)
            .map(|(fixture, x)| GroupMember {
                fixture,
                head: 0,
                grid: Some(patch::GridPos { x, y: 0 }),
            })
            .collect(),
        grid_width: 2,
        grid_height: 1,
    });
    s.groups.push(FixtureGroup {
        id: G,
        name: "Spots".into(),
        members: [A, B]
            .into_iter()
            .zip(0u16..)
            .map(|(fixture, x)| GroupMember {
                fixture,
                head: 0,
                grid: Some(patch::GridPos { x, y: 0 }),
            })
            .collect(),
        grid_width: 2,
        grid_height: 1,
    });
    s
}

fn with_scene(e: &mut Engine, values: Vec<SceneValue>) -> CommandOutcome {
    let function = Function {
        id: SCENE,
        folder: None,
        name: "scene".into(),
        kind: scene(SCENE.0, values, 0).kind,
    };
    let outcome = ok(e, 0, Command::SetFunction { function });
    ok(e, 0, Command::StartFunction { id: SCENE });
    outcome
}

fn with_matrix(e: &mut Engine, controls: MatrixControls) {
    with_matrix_on(e, G, controls);
}

fn with_matrix_on(e: &mut Engine, group: GroupId, controls: MatrixControls) -> CommandOutcome {
    let m = MatrixEffect {
        group,
        algorithm: MatrixAlgorithm::Chase {
            color: Color::WHITE,
            background: Color::BLACK,
            width: 1,
            tail: 0,
        },
        step: TimeValue::Ms(250),
        direction: Direction::Forward,
        axis: MatrixAxis::Horizontal,
        controls,
        run_mode: RunMode::Loop,
        fade_in: TimeValue::ZERO,
        fade_out: TimeValue::ZERO,
    };
    let function = Function {
        id: FX,
        folder: None,
        name: "chase".into(),
        kind: FunctionKind::MatrixEffect(m),
    };
    let outcome = ok(e, 0, Command::SetFunction { function });
    ok(e, 0, Command::StartFunction { id: FX });
    outcome
}

fn open() -> AttributeValue {
    AttributeValue::Strobe {
        strobe: StrobeValue::Open,
    }
}

#[test]
fn intensity_lands_in_the_dimmer_range() {
    let mut e = engine(show());
    with_scene(&mut e, vec![explicit(fixture(A), intensity(1.0))]);
    e.tick(0);
    assert_eq!(dmx(&e, SHUTTER_A), FULL);
    with_scene(&mut e, vec![explicit(fixture(A), intensity(0.5))]);
    e.tick(10 * MS);
    assert_eq!(dmx(&e, SHUTTER_A), 68);
}

#[test]
fn nothing_playing_closes_the_shutter_whatever_its_default() {
    // Many definitions open the shutter by default so that the lamp shows.
    let mut s = show();
    let spot = s.definitions.first_mut().unwrap();
    let shutter = spot
        .channels
        .iter_mut()
        .find(|c| c.attribute == Attribute::Shutter)
        .unwrap();
    shutter.default = 255;
    let mut e = engine(s);
    e.tick(0);
    assert_eq!(dmx(&e, SHUTTER_A), CLOSED);
    with_scene(&mut e, vec![explicit(fixture(A), intensity(1.0))]);
    e.tick(10 * MS);
    assert_eq!(dmx(&e, SHUTTER_A), FULL);
    ok(&mut e, 20 * MS, Command::StopFunction { id: SCENE });
    e.tick(30 * MS);
    assert_eq!(dmx(&e, SHUTTER_A), CLOSED, "released: closed again");
}

#[test]
fn a_dimmer_matrix_chases_across_the_heads() {
    let mut e = engine(show());
    with_matrix(&mut e, MatrixControls::Dimmer);
    e.tick(100 * MS);
    assert_eq!(dmx(&e, SHUTTER_A), FULL, "lit by the chase");
    assert_eq!(dmx(&e, SHUTTER_B), CLOSED, "dark: closed");
    e.tick(300 * MS);
    assert_eq!(dmx(&e, SHUTTER_A), CLOSED);
    assert_eq!(dmx(&e, SHUTTER_B), FULL);
}

#[test]
fn a_color_matrix_gives_its_level_to_the_dimmer_range() {
    // On the color controls every cell is at the effect's level (§7.5), its
    // color on the wheel: both heads at full, as with a real dimmer.
    let mut e = engine(show());
    with_matrix(&mut e, MatrixControls::Color);
    e.tick(100 * MS);
    assert_eq!(dmx(&e, SHUTTER_A), FULL);
    assert_eq!(dmx(&e, SHUTTER_B), FULL);
}

#[test]
fn a_strobe_open_or_closed_value_wins_over_the_dimmer() {
    let mut e = engine(show());
    with_matrix(&mut e, MatrixControls::Dimmer);
    with_scene(&mut e, vec![explicit(fixture(B), open())]);
    e.tick(100 * MS);
    assert_eq!(dmx(&e, SHUTTER_A), FULL, "the other head keeps the chase");
    assert_eq!(
        dmx(&e, SHUTTER_B),
        254,
        "open, though the chase wants it dark"
    );
}

#[test]
fn the_grand_master_scales_the_dimmer() {
    let mut e = engine(show());
    with_scene(&mut e, vec![explicit(fixture(A), intensity(1.0))]);
    ok(&mut e, 0, Command::SetGrandMaster { level: 0.5 });
    e.tick(0);
    assert_eq!(dmx(&e, SHUTTER_A), 68);
}

#[test]
fn blackout_closes_the_shutter_even_when_a_strobe_wins() {
    let mut e = engine(show());
    with_scene(
        &mut e,
        vec![
            explicit(fixture(A), intensity(1.0)),
            explicit(fixture(B), open()),
        ],
    );
    ok(&mut e, 0, Command::SetBlackout { on: true });
    e.tick(0);
    assert_eq!(dmx(&e, SHUTTER_A), CLOSED);
    assert_eq!(dmx(&e, SHUTTER_B), CLOSED);
}

#[test]
fn a_grand_master_at_zero_closes_the_shutter_too() {
    let mut e = engine(show());
    with_scene(&mut e, vec![explicit(fixture(B), open())]);
    ok(&mut e, 0, Command::SetGrandMaster { level: 0.0 });
    e.tick(0);
    assert_eq!(dmx(&e, SHUTTER_B), CLOSED);
}

// ---- a "dimmer/strobe" channel

#[test]
fn a_dimmer_strobe_channel_never_strobes_for_an_intensity() {
    // The range runs from 100% (8) down to 0% (134): before, an intensity
    // went across the whole byte and 60% landed in the strobe.
    let mut e = engine(show());
    for (level, expected) in [(1.0, 8), (0.5, 71), (0.6, 58), (0.0, 3)] {
        with_scene(&mut e, vec![explicit(fixture(WASH), intensity(level))]);
        e.tick(0);
        assert_eq!(dmx(&e, WASH_DIMMER), expected, "{level}");
    }
}

#[test]
fn the_colors_of_a_head_with_a_dimmer_strobe_channel_are_not_scaled() {
    let mut e = engine(show());
    with_scene(
        &mut e,
        vec![
            explicit(fixture(WASH), intensity(0.5)),
            explicit(
                fixture(WASH),
                AttributeValue::Color {
                    color: Color::new(1.0, 0.0, 0.0),
                },
            ),
        ],
    );
    e.tick(0);
    assert_eq!(dmx(&e, WASH_RED), 255);
    assert_eq!(dmx(&e, WASH_DIMMER), 71);
}

#[test]
fn a_strobe_goes_to_the_dimmer_strobe_channel_and_wins() {
    let mut e = engine(show());
    with_matrix_on(&mut e, G_OTHERS, MatrixControls::Dimmer);
    with_scene(&mut e, vec![explicit(fixture(WASH), open())]);
    e.tick(100 * MS);
    assert_eq!(dmx(&e, WASH_DIMMER), 247, "open, over the chase");
}

// ---- heads that cannot be dimmed

#[test]
fn an_intensity_for_a_head_without_one_is_reported() {
    let mut e = engine(show());
    let outcome = with_scene(&mut e, vec![explicit(fixture(DARK), intensity(1.0))]);
    assert!(
        outcome
            .warnings
            .iter()
            .any(|w| w.contains("no intensity channel")),
        "{:?}",
        outcome.warnings
    );
}

#[test]
fn a_matrix_over_a_head_without_intensity_is_reported() {
    let mut e = engine(show());
    let outcome = with_matrix_on(&mut e, G_OTHERS, MatrixControls::Dimmer);
    let about: Vec<_> = outcome
        .warnings
        .iter()
        .filter(|w| w.contains("no intensity channel"))
        .collect();
    assert_eq!(about.len(), 1, "{:?}", outcome.warnings);
    assert!(about[0].contains("Shutter Only Spot"), "{about:?}");
}

// ---- the Simple Desk

fn desk(address: u16, value: Option<u8>) -> Command {
    Command::SetChannel {
        universe: U1,
        address,
        value,
    }
}

#[test]
fn blackout_closes_a_shared_channel_set_from_the_desk() {
    let mut e = engine(show());
    ok(&mut e, 0, desk(WASH_DIMMER as u16, Some(200)));
    e.tick(0);
    assert_eq!(dmx(&e, WASH_DIMMER), 200, "a strobe from the desk");
    ok(&mut e, 0, Command::SetBlackout { on: true });
    e.tick(10 * MS);
    assert_eq!(dmx(&e, WASH_DIMMER), 3, "closed");
    ok(&mut e, 0, Command::SetBlackout { on: false });
    ok(&mut e, 0, Command::SetGrandMaster { level: 0.5 });
    e.tick(20 * MS);
    assert_eq!(
        dmx(&e, WASH_DIMMER),
        200,
        "the grand master cannot halve a strobe"
    );
    ok(&mut e, 0, Command::SetGrandMaster { level: 0.0 });
    e.tick(30 * MS);
    assert_eq!(dmx(&e, WASH_DIMMER), 3);
}

// ---- move in black

fn cue(number: f32, values: Vec<SceneValue>) -> Cue {
    Cue {
        number,
        name: format!("cue {number}"),
        values,
        timing: Timing::default(),
        follow: CueFollow::Manual,
        move_in_black: None,
    }
}

#[test]
fn move_in_black_keeps_a_shared_head_dark() {
    // Cue 2 opens the shutter of A: that lights it, so cue 1 presets its
    // position, but not the open shutter.
    let mut e = engine(show());
    let cues = CueList {
        cues: vec![
            cue(1.0, vec![explicit(fixture(B), intensity(1.0))]),
            cue(
                2.0,
                vec![
                    explicit(fixture(A), open()),
                    explicit(
                        fixture(A),
                        AttributeValue::Position {
                            pan: 270.0,
                            tilt: 0.0,
                        },
                    ),
                ],
            ),
        ],
        move_in_black: true,
    };
    let function = Function {
        id: FunctionId(20),
        folder: None,
        name: "cues".into(),
        kind: FunctionKind::CueList(cues),
    };
    ok(&mut e, 0, Command::SetFunction { function });
    ok(&mut e, 0, Command::CueGo { id: FunctionId(20) });
    e.tick(0);
    assert_eq!(dmx(&e, SHUTTER_A), CLOSED, "dark in cue 1");
    assert!(dmx(&e, 1) >= 127, "but already in position for cue 2");
}
