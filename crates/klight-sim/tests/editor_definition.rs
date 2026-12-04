//! A definition that went through the fixture editor's path (saved as a user
//! file, exported as `.qxf`) patches and plays exactly like the QLC+ one.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use klight_model::*;
use klight_sim::golden::{run, GoldenFrame, Scenario};
use klight_sim::scenario::*;

fn frames(definition: &FixtureDefinition) -> Vec<GoldenFrame> {
    let mode = definition.modes.first().unwrap().name.clone();
    let mut show = Show::new("editor");
    show.universes.push(Universe {
        id: U1,
        name: "U1".into(),
        output: None,
    });
    show.fixtures.push(PatchedFixture {
        id: FixtureId(1),
        name: "F".into(),
        definition: definition.key(),
        mode,
        universe: U1,
        address: 5,
        orientation: Orientation::default(),
        calibration: None,
        position_limits: None,
        areas: Vec::new(),
    });
    show.definitions = vec![definition.clone()];
    let values = vec![
        explicit(fixture(FixtureId(1)), intensity(0.8)),
        explicit(
            fixture(FixtureId(1)),
            AttributeValue::Color {
                color: Color::new(1.0, 0.5, 0.25),
            },
        ),
        explicit(
            fixture(FixtureId(1)),
            AttributeValue::Position {
                pan: 45.0,
                tilt: -30.0,
            },
        ),
    ];
    let s = Scenario {
        name: "editor".into(),
        show,
        commands: vec![
            (
                0,
                Command::SetFunction {
                    function: scene(1, values, 500),
                },
            ),
            (0, Command::StartFunction { id: FunctionId(1) }),
        ],
        samples: vec![0, 250_000, 700_000, 1_000_000],
        tick_us: 22_727,
    };
    run(&s).unwrap()
}

#[test]
fn definitions_from_the_editor_play_like_the_qlcplus_ones() {
    for text in [RGB_PAR, RGBW_PAR, DIMMER, SPOT, PIXEL_BAR] {
        let original = def(text);
        let reference = frames(&original);
        assert!(
            reference.iter().any(|f| !f.channels.is_empty()),
            "{}: the scenario lights nothing",
            original.model
        );

        // Saved by the editor and loaded back by the engine.
        let user_file = klight_fixtures::definition_to_json(&original);
        let (loaded, _) = klight_fixtures::definition_from_json(&user_file).unwrap();
        assert_eq!(frames(&loaded), reference, "{}: user file", original.model);

        // Exported as .qxf and imported again.
        let exported = klight_fixtures::parse_qxf(&klight_fixtures::write_qxf(&original)).unwrap();
        assert_eq!(frames(&exported), reference, "{}: .qxf", original.model);
    }
}
