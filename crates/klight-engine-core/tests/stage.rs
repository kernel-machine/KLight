//! The stage layout (SPEC §7.8): placing fixtures on the plan is an undoable
//! edit, refused in Show mode, and a fixture takes its placement with it.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_model::*;

fn at(fixture: FixtureId, x_m: f32) -> StagePlacement {
    StagePlacement {
        fixture,
        x_m,
        y_m: 2.0,
        height_m: 5.0,
        rotation_deg: 0.0,
        mount: Mount::Hung,
        pitch_deg: 0.0,
        roll_deg: 0.0,
    }
}

fn placed(e: &klight_engine_core::Engine) -> Vec<FixtureId> {
    e.show().stage.fixtures.iter().map(|p| p.fixture).collect()
}

fn place(e: &mut klight_engine_core::Engine, placements: Vec<StagePlacement>) {
    ok(e, 0, Command::PlaceFixtures { placements });
}

#[test]
fn a_drag_of_several_fixtures_is_one_undo_step() {
    let mut e = engine(test_show());
    place(&mut e, vec![at(DIM1, 1.0), at(DIM2, 2.0)]);
    place(&mut e, vec![at(DIM1, 3.0), at(DIM2, 4.0)]);
    ok(&mut e, 0, Command::Undo);
    assert_eq!(e.show().stage.fixtures, vec![at(DIM1, 1.0), at(DIM2, 2.0)]);
    ok(&mut e, 0, Command::Redo);
    assert_eq!(e.show().stage.fixtures, vec![at(DIM1, 3.0), at(DIM2, 4.0)]);
}

#[test]
fn placements_that_are_not_valid_are_refused_and_change_nothing() {
    let mut e = engine(test_show());
    let bad = StagePlacement {
        rotation_deg: f32::NAN,
        ..at(DIM2, 0.0)
    };
    for placements in [
        vec![at(DIM1, 1.0), bad],
        vec![at(DIM1, 1.0), at(FixtureId(99), 0.0)],
        vec![at(DIM1, 1.0), at(DIM1, 2.0)],
    ] {
        let r = err(&mut e, 0, Command::PlaceFixtures { placements });
        assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
    }
    assert!(placed(&e).is_empty());
}

#[test]
fn unplacing_takes_fixtures_off_the_plan() {
    let mut e = engine(test_show());
    place(&mut e, vec![at(DIM1, 1.0), at(DIM2, 2.0)]);
    ok(
        &mut e,
        0,
        Command::UnplaceFixtures {
            fixtures: vec![DIM1],
        },
    );
    assert_eq!(placed(&e), vec![DIM2]);
}

#[test]
fn the_stage_size_must_be_positive() {
    let mut e = engine(test_show());
    ok(
        &mut e,
        0,
        Command::SetStageSize {
            width_m: 20.0,
            depth_m: 10.0,
        },
    );
    assert_eq!(
        (e.show().stage.width_m, e.show().stage.depth_m),
        (20.0, 10.0)
    );
    let r = err(
        &mut e,
        0,
        Command::SetStageSize {
            width_m: 0.0,
            depth_m: 10.0,
        },
    );
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
}

#[test]
fn an_unpatched_fixture_leaves_the_plan_in_the_same_undo_step() {
    let mut e = engine(test_show());
    place(&mut e, vec![at(DIM1, 1.0), at(RGB, 2.0)]);
    ok(&mut e, 0, Command::UnpatchFixture { id: DIM1 });
    assert_eq!(placed(&e), vec![RGB]);
    ok(&mut e, 0, Command::Undo);
    assert_eq!(placed(&e), vec![DIM1, RGB]);
    ok(&mut e, 0, Command::RemoveUniverse { id: U1 });
    assert!(placed(&e).is_empty());
}

#[test]
fn the_layout_is_locked_in_show_mode() {
    let mut e = engine(test_show());
    ok(
        &mut e,
        0,
        Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        },
    );
    let r = err(
        &mut e,
        0,
        Command::PlaceFixtures {
            placements: vec![at(DIM1, 1.0)],
        },
    );
    assert!(matches!(r, CommandError::ShowModeLocked), "{r:?}");
}

#[test]
fn a_loaded_show_drops_placements_that_are_not_valid_and_warns() {
    let mut show = test_show();
    show.stage.fixtures = vec![at(DIM1, 1.0), at(DIM1, 2.0), at(FixtureId(99), 0.0)];
    let mut e = engine(Show::new("empty"));
    let out = ok(
        &mut e,
        0,
        Command::LoadShow {
            show: Box::new(show),
        },
    );
    assert_eq!(placed(&e), vec![DIM1]);
    assert_eq!(
        out.warnings
            .iter()
            .filter(|w| w.starts_with("stage placement dropped"))
            .count(),
        2,
        "{:?}",
        out.warnings
    );
}

#[test]
fn placing_fixtures_does_not_change_the_output() {
    let mut e = engine(test_show());
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: scene(1, vec![explicit(group(G_DIMMERS), intensity(0.5))], 0),
        },
    );
    ok(&mut e, 0, Command::StartFunction { id: FunctionId(1) });
    e.tick(1_000);
    let before = (dmx(&e, 1), dmx(&e, 2));
    place(&mut e, vec![at(DIM1, 1.0), at(DIM2, 2.0)]);
    e.tick(2_000);
    assert_eq!((dmx(&e, 1), dmx(&e, 2)), before);
}

// ---- what the stage panel draws, from the real engine output ----------------

fn stage_looks(e: &klight_engine_core::Engine) -> klight_fixtures::StageDecoder {
    let mut d = klight_fixtures::StageDecoder::build(e.show());
    if let Some(frame) = e.frame(U1) {
        d.set_frame(U1, frame);
    }
    d.decode();
    d
}

fn look_of(d: &klight_fixtures::StageDecoder, f: FixtureId) -> klight_fixtures::decode::HeadLook {
    let i = d.heads().iter().position(|h| h.fixture == f).unwrap();
    d.looks()[i].clone()
}

#[test]
fn the_decoder_sees_what_the_engine_sends() {
    let mut e = engine(test_show());
    place(&mut e, vec![at(DIM1, 1.0), at(DIM2, 2.0), at(RGB, 3.0)]);
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: scene(
                1,
                vec![
                    explicit(
                        fixture(RGB),
                        AttributeValue::Color {
                            color: Color {
                                r: 1.0,
                                g: 0.0,
                                b: 0.0,
                            },
                        },
                    ),
                    explicit(fixture(RGB), intensity(1.0)),
                    explicit(fixture(DIM1), intensity(0.5)),
                ],
                0,
            ),
        },
    );
    ok(&mut e, 0, Command::StartFunction { id: FunctionId(1) });
    e.tick(1_000);
    let d = stage_looks(&e);
    let red = look_of(&d, RGB);
    let c = red.color.unwrap();
    assert!(c.r > 0.99 && c.g < 0.01 && c.b < 0.01, "{red:?}");
    let dim = look_of(&d, DIM1);
    assert!((dim.intensity - 0.5).abs() < 0.01, "{dim:?}");
    let off = look_of(&d, DIM2);
    assert_eq!(off.intensity, 0.0);
}
