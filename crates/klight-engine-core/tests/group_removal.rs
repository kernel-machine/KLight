//! Deleting a group leaves nothing in the show that still names it: what is
//! only about the group (an effect, a palette button) keeps the group from
//! being deleted, and says so; what is about lights (values of scenes and
//! cues, channel faders) lets it go.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::function::{Direction, MovementShape, RunMode};
use klight_model::vc::{ButtonAction, VirtualConsole, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const FX: FunctionId = FunctionId(50);

fn movement(group: GroupId) -> FunctionKind {
    FunctionKind::MovementEffect(MovementEffect {
        group,
        shape: MovementShape::Circle,
        center_pan: 0.0,
        center_tilt: 0.0,
        width: 10.0,
        height: 10.0,
        period: TimeValue::Ms(1000),
        phase_spread: 0.0,
        direction: Direction::Forward,
        rotation: 0.0,
        mirror: MovementMirror::None,
        run_mode: RunMode::Loop,
        relative: false,
        area: None,
        fade_in: TimeValue::ZERO,
        fade_out: TimeValue::ZERO,
    })
}

fn matrix(group: GroupId) -> FunctionKind {
    FunctionKind::MatrixEffect(MatrixEffect {
        group,
        algorithm: MatrixAlgorithm::Chase {
            color: Color::WHITE,
            background: Color::BLACK,
            width: 1,
            tail: 0,
        },
        step: TimeValue::Ms(1000),
        direction: Direction::Forward,
        axis: MatrixAxis::Horizontal,
        controls: MatrixControls::Color,
        run_mode: RunMode::Loop,
        fade_in: TimeValue::ZERO,
        fade_out: TimeValue::ZERO,
    })
}

fn set(e: &mut Engine, name: &str, kind: FunctionKind) {
    let function = Function {
        id: FX,
        folder: None,
        name: name.into(),
        kind,
    };
    ok(e, 0, Command::SetFunction { function });
}

fn refused(e: &mut Engine, group: GroupId) -> String {
    match err(e, 0, Command::RemoveGroup { id: group }) {
        CommandError::InvalidValue { reason } => reason,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_group_moved_by_an_effect_is_not_deleted() {
    for (name, kind) in [("Circle", movement(G_SPOTS)), ("Chase", matrix(G_SPOTS))] {
        let mut e = engine(test_show());
        set(&mut e, name, kind);
        let reason = refused(&mut e, G_SPOTS);
        assert!(reason.contains(name), "{reason}");
        assert!(e.show().group(G_SPOTS).is_some());
        // Once the effect is gone the group can go.
        ok(&mut e, 0, Command::RemoveFunction { id: FX });
        ok(&mut e, 0, Command::RemoveGroup { id: G_SPOTS });
        assert!(e.show().group(G_SPOTS).is_none());
    }
    // An effect on another group does not hold it.
    let mut e = engine(test_show());
    set(&mut e, "Circle", movement(G_SPOTS));
    ok(&mut e, 0, Command::RemoveGroup { id: G_DIMMERS });
}

#[test]
fn a_group_of_a_palette_button_is_not_deleted() {
    let mut e = engine(test_show());
    ok(
        &mut e,
        0,
        Command::SetPalette {
            palette: Palette {
                id: PaletteId(1),
                name: "Red".into(),
                kind: PaletteKind::Color,
                generic: vec![AttributeValue::Color {
                    color: Color {
                        r: 1.0,
                        g: 0.0,
                        b: 0.0,
                    },
                }],
                per_fixture: vec![],
            },
        },
    );
    let button = Widget {
        id: WidgetId(7),
        kind: WidgetKind::Button {
            action: ButtonAction::Palette,
        },
        props: WidgetProps {
            label: "Red pixels".into(),
            palette: Some(PaletteId(1)),
            group: Some(G_PIXELS),
            ..WidgetProps::default()
        },
        function: None,
        children: Vec::new(),
    };
    let console = |widgets| Command::SetVirtualConsole {
        console: VirtualConsole { widgets },
    };
    ok(&mut e, 0, console(vec![button]));
    let reason = refused(&mut e, G_PIXELS);
    assert!(reason.contains("Red pixels"), "{reason}");
    assert!(e.show().group(G_PIXELS).is_some());
    ok(&mut e, 0, console(Vec::new()));
    ok(&mut e, 0, Command::RemoveGroup { id: G_PIXELS });
}

// A button that was a palette button and became something else keeps the
// group in its props, where the editor no longer shows it: it must not hold
// the group, and loses it when the group goes.
#[test]
fn a_button_that_is_no_longer_a_palette_button_does_not_hold_the_group() {
    let mut e = engine(test_show());
    let button = Widget {
        id: WidgetId(7),
        kind: WidgetKind::Button {
            action: ButtonAction::Toggle,
        },
        props: WidgetProps {
            label: "Was red pixels".into(),
            group: Some(G_PIXELS),
            ..WidgetProps::default()
        },
        function: None,
        children: Vec::new(),
    };
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![button],
            },
        },
    );
    ok(&mut e, 0, Command::RemoveGroup { id: G_PIXELS });
    assert!(e.show().group(G_PIXELS).is_none());
    assert_eq!(e.show().virtual_console.widgets[0].props.group, None);
}

#[test]
fn deleting_a_group_takes_its_values_out_of_the_cues() {
    let mut e = engine(test_show());
    let cue = |number: f32, values| Cue {
        number,
        name: String::new(),
        values,
        timing: Timing::default(),
        follow: CueFollow::default(),
        move_in_black: None,
    };
    let red = explicit(group(G_SPOTS), intensity(1.0));
    let mine = explicit(fixture(SPOT1), intensity(0.5));
    let other = explicit(fixture(RGB), intensity(1.0));
    set(
        &mut e,
        "Cues",
        FunctionKind::CueList(CueList {
            cues: vec![
                cue(1.0, vec![red.clone(), mine.clone()]),
                cue(2.0, vec![red, other.clone()]),
            ],
            move_in_black: false,
        }),
    );
    ok(&mut e, 0, Command::RemoveGroup { id: G_SPOTS });
    let FunctionKind::CueList(list) = &e.show().function(FX).unwrap().kind else {
        panic!("not a cue list");
    };
    // A fixture of the group, set on its own, is still there: a cue has no
    // lights of its own, only values.
    assert_eq!(list.cues[0].values, [mine]);
    assert_eq!(list.cues[1].values, [other]);
}

#[test]
fn deleting_fixtures_takes_their_values_out_of_the_cues() {
    let mut e = engine(test_show());
    let head = Target::Head { id: DIM1, head: 0 };
    let keep = explicit(fixture(RGB), intensity(1.0));
    set(
        &mut e,
        "Cues",
        FunctionKind::CueList(CueList {
            cues: vec![Cue {
                number: 1.0,
                name: String::new(),
                values: vec![
                    explicit(fixture(DIM1), intensity(1.0)),
                    explicit(head, intensity(1.0)),
                    keep.clone(),
                ],
                timing: Timing::default(),
                follow: CueFollow::default(),
                move_in_black: None,
            }],
            move_in_black: false,
        }),
    );
    ok(&mut e, 0, Command::UnpatchFixture { id: DIM1 });
    let FunctionKind::CueList(list) = &e.show().function(FX).unwrap().kind else {
        panic!("not a cue list");
    };
    assert_eq!(list.cues[0].values, [keep]);
}
