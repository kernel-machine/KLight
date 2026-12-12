//! Patterns of an animation widget: a list of movements that play one at a
//! time, and a frame (center, width, height) that belongs to the widget
//! (SPEC §7.6, *Movement patterns and frame*).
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
use klight_model::vc::{VirtualConsole, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const A: FunctionId = FunctionId(30);
const B: FunctionId = FunctionId(31);
const ON_AREA: FunctionId = FunctionId(32);
const SCENE: FunctionId = FunctionId(1);
const WIDGET: WidgetId = WidgetId(1);

fn movement(shape: MovementShape) -> MovementEffect {
    MovementEffect {
        group: G_SPOTS,
        shape,
        center_pan: 0.0,
        center_tilt: 0.0,
        width: 60.0,
        height: 20.0,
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
    }
}

fn function(id: FunctionId, effect: MovementEffect) -> Function {
    Function {
        id,
        folder: None,
        name: format!("m{}", id.0),
        kind: FunctionKind::MovementEffect(effect),
    }
}

fn animation(function: FunctionId, patterns: Vec<FunctionId>) -> Widget {
    Widget {
        id: WIDGET,
        kind: WidgetKind::Animation,
        props: WidgetProps {
            patterns,
            ..WidgetProps::default()
        },
        function: Some(function),
        children: Vec::new(),
    }
}

fn rig(patterns: Vec<FunctionId>) -> Engine {
    let mut e = engine(test_show());
    ok(
        &mut e,
        0,
        Command::AddArea {
            name: "Floor".into(),
        },
    );
    for f in [
        function(A, movement(MovementShape::Circle)),
        function(B, movement(MovementShape::Line)),
        function(
            ON_AREA,
            MovementEffect {
                area: Some(e.show().areas[0].id),
                ..movement(MovementShape::Circle)
            },
        ),
    ] {
        ok(&mut e, 0, Command::SetFunction { function: f });
    }
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![animation(A, patterns)],
            },
        },
    );
    e
}

fn playing(e: &Engine) -> Vec<FunctionId> {
    e.snapshot().state.active.iter().map(|a| a.id).collect()
}

fn selected(e: &Engine) -> Option<FunctionId> {
    e.snapshot()
        .state
        .pattern_selection
        .iter()
        .find(|s| s.widget == WIDGET)
        .map(|s| s.function)
}

fn select(e: &mut Engine, function: FunctionId) {
    ok(
        e,
        0,
        Command::SelectAnimationPattern {
            widget: WIDGET,
            function,
        },
    );
}

fn frame(e: &mut Engine, value: EffectOverride) {
    ok(
        e,
        0,
        Command::SetAnimationFrame {
            widget: WIDGET,
            value,
        },
    );
}

#[test]
fn the_patterns_of_a_widget_are_the_bound_function_then_the_others_once() {
    let w = animation(A, vec![B, A, B, SCENE]);
    assert_eq!(w.patterns(), vec![A, B, SCENE]);
    let mut other = animation(A, vec![B]);
    other.kind = WidgetKind::Label;
    assert!(other.patterns().is_empty());
    let many: Vec<_> = (100..140).map(FunctionId).collect();
    assert_eq!(animation(A, many).patterns().len(), 16);
}

#[test]
fn pressing_a_pattern_plays_it_and_stops_the_others() {
    let mut e = rig(vec![B]);
    select(&mut e, A);
    assert_eq!(playing(&e), vec![A]);
    assert_eq!(selected(&e), Some(A));
    select(&mut e, B);
    assert_eq!(playing(&e), vec![B]);
    assert_eq!(selected(&e), Some(B));
    // The one that plays is stopped by pressing it again; it stays selected.
    select(&mut e, B);
    assert!(playing(&e).is_empty());
    assert_eq!(selected(&e), Some(B));
}

#[test]
fn a_function_that_is_not_a_pattern_is_an_error() {
    let mut e = rig(vec![B]);
    err(
        &mut e,
        0,
        Command::SelectAnimationPattern {
            widget: WIDGET,
            function: ON_AREA,
        },
    );
    err(
        &mut e,
        0,
        Command::SelectAnimationPattern {
            widget: WidgetId(99),
            function: A,
        },
    );
    assert!(playing(&e).is_empty());
}

#[test]
fn the_frame_is_written_to_every_pattern_and_kept_when_the_pattern_changes() {
    let mut e = rig(vec![B]);
    frame(&mut e, EffectOverride::CenterPan(40.0));
    frame(&mut e, EffectOverride::Width(90.0));
    let o = &e.snapshot().state.effect_overrides;
    assert_eq!(o.len(), 2);
    assert!(o
        .iter()
        .all(|o| o.center_pan == Some(40.0) && o.width == Some(90.0)));
    select(&mut e, B);
    assert_eq!(playing(&e), vec![B]);
    assert_eq!(e.snapshot().state.effect_overrides.len(), 2);
}

#[test]
fn patterns_that_do_not_share_their_units_refuse_the_frame() {
    let mut e = rig(vec![ON_AREA]);
    let error = err(
        &mut e,
        0,
        Command::SetAnimationFrame {
            widget: WIDGET,
            value: EffectOverride::CenterPan(10.0),
        },
    );
    // The message names the pattern that differs from the first one.
    assert!(error.to_string().contains("m32"), "{error}");
    assert!(e.snapshot().state.effect_overrides.is_empty());
    // Only the frame can be written this way.
    let mut e = rig(vec![B]);
    err(
        &mut e,
        0,
        Command::SetAnimationFrame {
            widget: WIDGET,
            value: EffectOverride::Size(1.0),
        },
    );
}

#[test]
fn a_missing_pattern_is_skipped() {
    let mut e = rig(vec![B, FunctionId(77)]);
    frame(&mut e, EffectOverride::Height(5.0));
    assert_eq!(e.snapshot().state.effect_overrides.len(), 2);
    err(
        &mut e,
        0,
        Command::SelectAnimationPattern {
            widget: WIDGET,
            function: FunctionId(77),
        },
    );
}

#[test]
fn loading_a_show_forgets_the_selection() {
    let mut e = rig(vec![B]);
    select(&mut e, B);
    assert_eq!(selected(&e), Some(B));
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![animation(A, vec![])],
            },
        },
    );
    // The widget has no pattern B any more.
    assert_eq!(selected(&e), None);
}

#[test]
fn deleting_the_selected_pattern_forgets_the_selection() {
    // Regression: the selection outlived its function, so the controllers
    // acted on a missing function instead of the first pattern left.
    let mut e = rig(vec![B]);
    select(&mut e, B);
    ok(&mut e, 0, Command::StopFunction { id: B });
    ok(&mut e, 0, Command::RemoveFunction { id: B });
    assert_eq!(selected(&e), None);
    assert_eq!(
        e.show()
            .animation_target(WIDGET, &e.snapshot().state.pattern_selection),
        Some(A)
    );
}

#[test]
fn a_pattern_added_after_the_frame_starts_where_the_last_one_was_drawn() {
    const C: FunctionId = FunctionId(33);
    let mut e = rig(vec![B]);
    frame(&mut e, EffectOverride::CenterPan(40.0));
    frame(&mut e, EffectOverride::Height(5.0));
    select(&mut e, B);
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: function(C, movement(MovementShape::Eight)),
        },
    );
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![animation(A, vec![B, C])],
            },
        },
    );
    select(&mut e, C);
    assert_eq!(playing(&e), vec![C]);
    let o = e.snapshot().state.effect_overrides;
    let c = o.iter().find(|o| o.function == C).expect("C has the frame");
    assert_eq!(c.center_pan, Some(40.0));
    assert_eq!(c.height, Some(5.0));
    assert_eq!(c.width, None);
}
