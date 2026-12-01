//! Keys of the computer keyboard drive widgets like any other control:
//! press and release, no retrigger on key repeat, pages respected.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use klight_input::mapping::{InputEvent, Mapper};
use klight_model::input_map::{InputMapping, InputMessage, InputTarget, KEYBOARD_DEVICE};
use klight_model::vc::{ButtonAction, FramePage, VirtualConsole, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const FRAME: WidgetId = WidgetId(1);
const A: WidgetId = WidgetId(2); // page 0
const B: WidgetId = WidgetId(3); // page 1

fn key_message(code: &str, shift: bool) -> InputMessage {
    InputMessage::Key {
        code: code.into(),
        ctrl: false,
        shift,
        alt: false,
    }
}

fn key(code: &str, shift: bool, down: bool) -> InputEvent {
    InputEvent::Key {
        code: code.into(),
        ctrl: false,
        shift,
        alt: false,
        down,
    }
}

fn button(id: WidgetId, page: u16) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Button {
            action: ButtonAction::Flash,
        },
        props: WidgetProps {
            page,
            ..WidgetProps::default()
        },
        function: Some(FunctionId(1)),
        children: Vec::new(),
    }
}

fn map(id: u32, message: InputMessage, target: InputTarget) -> InputMapping {
    InputMapping {
        id: MappingId(id),
        device: KEYBOARD_DEVICE.into(),
        message,
        target,
    }
}

fn show() -> Show {
    let mut show = Show::new("t");
    show.virtual_console = VirtualConsole {
        widgets: vec![Widget {
            id: FRAME,
            kind: WidgetKind::Frame {
                pages: 2,
                circular: false,
                page_names: Vec::new(),
            },
            props: WidgetProps::default(),
            function: None,
            children: vec![button(A, 0), button(B, 1)],
        }],
    };
    show.input_mappings = vec![
        map(1, key_message("KeyA", false), InputTarget::Widget { id: A }),
        map(2, key_message("KeyB", false), InputTarget::Widget { id: B }),
        map(3, key_message("KeyA", true), InputTarget::Blackout),
    ];
    show
}

fn snapshot(seq: u64, page: u16) -> RuntimeSnapshot {
    let mut rt = RuntimeSnapshot {
        seq,
        ..RuntimeSnapshot::default()
    };
    rt.state.frame_pages = vec![FramePage { frame: FRAME, page }];
    rt
}

fn send(m: &mut Mapper, rt: &RuntimeSnapshot, e: InputEvent) -> Vec<Command> {
    m.translate(&show(), rt, KEYBOARD_DEVICE, &e)
}

#[test]
fn a_key_presses_and_releases_its_widget_like_a_click() {
    let mut m = Mapper::new();
    let rt = snapshot(1, 0);
    assert_eq!(
        send(&mut m, &rt, key("KeyA", false, true)),
        vec![Command::WidgetPress { id: A }]
    );
    assert_eq!(
        send(&mut m, &rt, key("KeyA", false, false)),
        vec![Command::WidgetRelease { id: A }]
    );
}

#[test]
fn key_repeat_does_not_press_again() {
    let mut m = Mapper::new();
    let rt = snapshot(1, 0);
    assert_eq!(send(&mut m, &rt, key("KeyA", false, true)).len(), 1);
    for _ in 0..5 {
        assert_eq!(send(&mut m, &rt, key("KeyA", false, true)), vec![]);
    }
    assert_eq!(
        send(&mut m, &rt, key("KeyA", false, false)),
        vec![Command::WidgetRelease { id: A }]
    );
}

#[test]
fn a_key_of_a_hidden_page_does_nothing() {
    let mut m = Mapper::new();
    assert_eq!(
        send(&mut m, &snapshot(1, 0), key("KeyB", false, true)),
        vec![]
    );
    assert_eq!(
        send(&mut m, &snapshot(2, 1), key("KeyB", false, true)),
        vec![Command::WidgetPress { id: B }]
    );
}

#[test]
fn a_key_held_while_the_page_changes_is_released() {
    let mut m = Mapper::new();
    assert_eq!(
        send(&mut m, &snapshot(1, 0), key("KeyA", false, true)),
        vec![Command::WidgetPress { id: A }]
    );
    assert_eq!(
        send(&mut m, &snapshot(2, 1), key("KeyA", false, false)),
        vec![Command::WidgetRelease { id: A }]
    );
}

#[test]
fn modifiers_are_part_of_the_binding() {
    let mut m = Mapper::new();
    let rt = snapshot(1, 0);
    assert_eq!(
        send(&mut m, &rt, key("KeyA", true, true)),
        vec![Command::SetBlackout { on: true }]
    );
}

#[test]
fn an_unbound_key_does_nothing() {
    let mut m = Mapper::new();
    assert_eq!(
        send(&mut m, &snapshot(1, 0), key("KeyZ", false, true)),
        vec![]
    );
}
