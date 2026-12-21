//! Controls of an animation widget on a controller (SPEC §7.6, *Animation
//! widget*): buttons start, stop and reset the effect, faders change it with
//! soft takeover.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use klight_input::feedback::{ControllerProfile, FeedbackTime, FeedbackTracker};
use klight_input::mapping::{InputEvent, Mapper};
use klight_input::midi::MidiEvent;
use klight_model::function::{Direction, RunMode};
use klight_model::input_map::{InputMapping, InputMessage, InputTarget};
use klight_model::runtime::ActiveFunction;
use klight_model::vc::{VirtualConsole, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const ANIM: WidgetId = WidgetId(1);
const FX: FunctionId = FunctionId(10);
const KEY: InputMessage = InputMessage::MidiNote {
    channel: 0,
    note: 36,
};
const RESET_KEY: InputMessage = InputMessage::MidiNote {
    channel: 0,
    note: 37,
};
const LEVEL_CC: InputMessage = InputMessage::MidiCc {
    channel: 0,
    controller: 7,
};
const SPEED_CC: InputMessage = InputMessage::MidiCc {
    channel: 0,
    controller: 8,
};
const SIZE_CC: InputMessage = InputMessage::MidiCc {
    channel: 0,
    controller: 9,
};

fn map(id: u32, message: InputMessage, control: AnimationControl) -> InputMapping {
    InputMapping {
        id: MappingId(id),
        device: "pad".into(),
        message,
        target: InputTarget::Animation {
            widget: ANIM,
            control,
        },
    }
}

/// An animation widget bound to a matrix chase.
fn show() -> Show {
    let mut show = Show::new("t");
    show.functions.push(Function {
        id: FX,
        folder: None,
        name: "chase".into(),
        kind: FunctionKind::MatrixEffect(MatrixEffect {
            group: GroupId(1),
            algorithm: MatrixAlgorithm::Chase {
                color: Color::RED,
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
        }),
    });
    show.virtual_console = VirtualConsole {
        widgets: vec![Widget {
            id: ANIM,
            kind: WidgetKind::Animation,
            props: WidgetProps::default(),
            function: Some(FX),
            children: Vec::new(),
        }],
    };
    show.input_mappings = vec![
        map(1, KEY, AnimationControl::StartStop),
        map(2, RESET_KEY, AnimationControl::Reset),
        map(3, LEVEL_CC, AnimationControl::Level),
        map(4, SPEED_CC, AnimationControl::Speed),
        // A matrix has no size: this mapping does nothing.
        map(5, SIZE_CC, AnimationControl::Size),
    ];
    show
}

fn running(speed: f32) -> RuntimeSnapshot {
    let mut rt = RuntimeSnapshot::default();
    rt.state.active = vec![ActiveFunction {
        id: FX,
        level: 1.0,
        position: None,
        paused: false,
        speed,
        playing: Vec::new(),
        shuffle: None,
        pending: false,
    }];
    rt
}

fn note(n: u8, on: bool) -> InputEvent {
    InputEvent::Midi(if on {
        MidiEvent::NoteOn {
            channel: 0,
            note: n,
            velocity: 127,
        }
    } else {
        MidiEvent::NoteOff {
            channel: 0,
            note: n,
            velocity: 0,
        }
    })
}

fn cc(controller: u8, value: u8) -> InputEvent {
    InputEvent::Midi(MidiEvent::ControlChange {
        channel: 0,
        controller,
        value,
    })
}

#[test]
fn the_start_stop_key_toggles_the_effect_and_reset_clears_it() {
    let show = show();
    let mut m = Mapper::default();
    let stopped = RuntimeSnapshot::default();
    assert_eq!(
        m.translate(&show, &stopped, "pad", &note(36, true)),
        vec![Command::StartFunction { id: FX }]
    );
    assert!(m
        .translate(&show, &stopped, "pad", &note(36, false))
        .is_empty());
    assert_eq!(
        m.translate(&show, &running(1.0), "pad", &note(36, true)),
        vec![Command::StopFunction { id: FX }]
    );
    assert_eq!(
        m.translate(&show, &stopped, "pad", &note(37, true)),
        vec![Command::ResetEffectOverrides { id: FX }]
    );
}

#[test]
fn a_level_fader_catches_the_effect_before_moving_it() {
    let show = show();
    let mut m = Mapper::default();
    let rt = running(1.0);
    // Level is 1 (nothing overridden): a fader at the bottom does nothing.
    assert!(m.translate(&show, &rt, "pad", &cc(7, 0)).is_empty());
    assert!(m.translate(&show, &rt, "pad", &cc(7, 60)).is_empty());
    // At the top it has caught it, and moves it from there.
    assert_eq!(
        m.translate(&show, &rt, "pad", &cc(7, 127)),
        vec![Command::SetEffectOverride {
            id: FX,
            value: EffectOverride::Level(1.0)
        }]
    );
    let mut rt = rt;
    let mut o = EffectOverrides::new(FX);
    o.level = Some(1.0);
    rt.state.effect_overrides = vec![o];
    let out = m.translate(&show, &rt, "pad", &cc(7, 120));
    assert!(
        matches!(
            out[..],
            [Command::SetEffectOverride {
                value: EffectOverride::Level(v),
                ..
            }] if (v - 120.0 / 127.0).abs() < 1e-6
        ),
        "{out:?}"
    );
}

#[test]
fn a_speed_fader_drives_a_running_effect_only() {
    let show = show();
    let mut m = Mapper::default();
    // Speed 1 sits in the middle.
    let out = m.translate(&show, &running(1.0), "pad", &cc(8, 64));
    assert!(
        matches!(out[..], [Command::SetFunctionSpeed { id: FX, speed }] if (speed - 1.0).abs() < 0.05),
        "{out:?}"
    );
    let mut m = Mapper::default();
    assert!(m
        .translate(&show, &RuntimeSnapshot::default(), "pad", &cc(8, 64))
        .is_empty());
}

#[test]
fn a_control_the_effect_does_not_have_does_nothing() {
    let show = show();
    let mut m = Mapper::default();
    for v in [0, 64, 127] {
        assert!(m
            .translate(&show, &running(1.0), "pad", &cc(9, v))
            .is_empty());
    }
}

#[test]
fn the_start_stop_led_is_lit_while_the_effect_runs() {
    let show = show();
    let p = ControllerProfile::from_toml("name = \"x\"\nkind = \"on_off\"\n").unwrap();
    let at = FeedbackTime::default();
    let mut t = FeedbackTracker::default();
    let lit = t.update(&show, &running(1.0), "pad", &p, at, 100);
    assert!(lit.contains(&vec![0x90, 36, 127]), "{lit:?}");
    let stopped = RuntimeSnapshot {
        seq: 1,
        ..RuntimeSnapshot::default()
    };
    let dark = t.update(&show, &stopped, "pad", &p, at, 100);
    assert!(dark.contains(&vec![0x90, 36, 0]), "{dark:?}");
    // Reset has no light.
    assert!(
        !lit.iter().chain(&dark).any(|b| b[1] == 37),
        "{lit:?} {dark:?}"
    );
}

/// The same widget with two more movements as patterns (SPEC §7.6,
/// *Movement patterns and frame*): the controls act on the selected one.
fn patterns_show() -> Show {
    let mut show = show();
    let movement = |id: u32| Function {
        id: FunctionId(id),
        folder: None,
        name: format!("m{id}"),
        kind: FunctionKind::MovementEffect(MovementEffect {
            group: GroupId(1),
            shape: klight_model::function::MovementShape::Circle,
            center_pan: 0.0,
            center_tilt: 0.0,
            width: 40.0,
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
        }),
    };
    show.functions = vec![movement(20), movement(21), movement(22)];
    show.virtual_console.widgets[0].function = Some(FunctionId(20));
    show.virtual_console.widgets[0].props.patterns = vec![FunctionId(21), FunctionId(22)];
    show.input_mappings = vec![
        map(1, KEY, AnimationControl::StartStop),
        map(2, RESET_KEY, AnimationControl::Reset),
        map(5, SIZE_CC, AnimationControl::Size),
    ];
    show
}

#[test]
fn the_controls_act_on_the_selected_pattern_and_reset_clears_them_all() {
    let show = patterns_show();
    let mut m = Mapper::default();
    let mut rt = RuntimeSnapshot::default();
    // Nothing selected: the first pattern, the bound function.
    assert_eq!(
        m.translate(&show, &rt, "pad", &note(36, true)),
        vec![Command::StartFunction { id: FunctionId(20) }]
    );
    rt.state.pattern_selection = vec![PatternSelection {
        widget: ANIM,
        function: FunctionId(22),
    }];
    assert_eq!(m.translate(&show, &rt, "pad", &note(36, false)), vec![]);
    assert_eq!(
        m.translate(&show, &rt, "pad", &note(36, true)),
        vec![Command::StartFunction { id: FunctionId(22) }]
    );
    assert_eq!(
        m.translate(&show, &rt, "pad", &note(37, true)),
        vec![
            Command::ResetEffectOverrides { id: FunctionId(20) },
            Command::ResetEffectOverrides { id: FunctionId(21) },
            Command::ResetEffectOverrides { id: FunctionId(22) },
        ]
    );
    // A selection that is no longer a pattern is ignored.
    m.translate(&show, &rt, "pad", &note(36, false));
    rt.state.pattern_selection[0].function = FunctionId(99);
    assert_eq!(
        m.translate(&show, &rt, "pad", &note(36, true)),
        vec![Command::StartFunction { id: FunctionId(20) }]
    );
}

#[test]
fn a_deleted_pattern_is_skipped_by_the_controls_and_by_reset() {
    // Regression: with the bound movement deleted, the controls went dead
    // (they fell back to the missing bound function) while the console
    // widget acted on the first movement left, and Reset sent a reset for
    // the missing function, refused by the engine.
    let mut show = patterns_show();
    show.functions.retain(|f| f.id != FunctionId(20));
    let mut m = Mapper::default();
    let rt = RuntimeSnapshot::default();
    assert_eq!(
        m.translate(&show, &rt, "pad", &note(36, true)),
        vec![Command::StartFunction { id: FunctionId(21) }]
    );
    assert_eq!(
        m.translate(&show, &rt, "pad", &note(37, true)),
        vec![
            Command::ResetEffectOverrides { id: FunctionId(21) },
            Command::ResetEffectOverrides { id: FunctionId(22) },
        ]
    );
}

#[test]
fn a_widget_rebound_to_a_matrix_has_no_patterns() {
    // Regression: the patterns stay in the props when the widget is bound to
    // a matrix (so that binding a movement again restores them), but a
    // widget on a matrix has none (SPEC §7.6).
    let mut show = patterns_show();
    show.functions.push(show_matrix());
    show.virtual_console.widgets[0].function = Some(FX);
    assert!(show.animation_patterns(ANIM).is_empty());
    assert_eq!(
        show.animation_target(
            ANIM,
            &[PatternSelection {
                widget: ANIM,
                function: FunctionId(21),
            }]
        ),
        Some(FX)
    );
    let mut m = Mapper::default();
    let rt = RuntimeSnapshot::default();
    assert_eq!(
        m.translate(&show, &rt, "pad", &note(37, true)),
        vec![Command::ResetEffectOverrides { id: FX }]
    );
}

/// The matrix chase of [`show`].
fn show_matrix() -> Function {
    show().functions.into_iter().find(|f| f.id == FX).unwrap()
}
