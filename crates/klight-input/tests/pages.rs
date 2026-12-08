//! Controllers and frame pages: a key drives the widget of the page that is
//! showing, and its LED follows.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use klight_input::feedback::{ControllerProfile, FeedbackTime, FeedbackTracker};
use klight_input::mapping::{InputEvent, Mapper};
use klight_input::midi::MidiEvent;
use klight_model::input_map::{InputMapping, InputMessage, InputTarget};
use klight_model::runtime::ActiveFunction;
use klight_model::vc::{
    ButtonAction, FramePage, SliderMode, VirtualConsole, Widget, WidgetKind, WidgetProps,
};
use klight_model::*;

const FRAME: WidgetId = WidgetId(1);
const A: WidgetId = WidgetId(2); // page 0
const B: WidgetId = WidgetId(3); // page 1
const KEY: InputMessage = InputMessage::MidiNote {
    channel: 0,
    note: 36,
};
const NEXT_KEY: InputMessage = InputMessage::MidiNote {
    channel: 0,
    note: 37,
};

fn button(id: WidgetId, page: u16, f: u32) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Button {
            action: ButtonAction::Toggle,
        },
        props: WidgetProps {
            page,
            ..WidgetProps::default()
        },
        function: Some(FunctionId(f)),
        children: Vec::new(),
    }
}

fn map(id: u32, message: InputMessage, target: InputTarget) -> InputMapping {
    InputMapping {
        id: MappingId(id),
        device: "pad".into(),
        message,
        target,
    }
}

/// A frame of two pages, a button on each, both on the same key.
fn show(circular: bool) -> Show {
    let mut show = Show::new("t");
    show.virtual_console = VirtualConsole {
        widgets: vec![Widget {
            id: FRAME,
            kind: WidgetKind::Frame {
                pages: 2,
                circular,
                page_names: Vec::new(),
            },
            props: WidgetProps::default(),
            function: None,
            children: vec![button(A, 0, 1), button(B, 1, 2)],
        }],
    };
    show.input_mappings = vec![
        map(1, KEY, InputTarget::Widget { id: A }),
        map(2, KEY, InputTarget::Widget { id: B }),
        map(3, NEXT_KEY, InputTarget::FramePageNext { frame: FRAME }),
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

fn note(on: bool) -> InputEvent {
    InputEvent::Midi(if on {
        MidiEvent::NoteOn {
            channel: 0,
            note: 36,
            velocity: 127,
        }
    } else {
        MidiEvent::NoteOff {
            channel: 0,
            note: 36,
            velocity: 0,
        }
    })
}

/// The messages for the key under test (the page buttons have their own LEDs).
fn key36(messages: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    messages.into_iter().filter(|b| b[1] == 36).collect()
}

fn on_off() -> ControllerProfile {
    ControllerProfile::from_toml("name = \"x\"\nkind = \"on_off\"\n").unwrap()
}

#[test]
fn the_same_key_drives_the_widget_of_the_page_showing() {
    let show = show(false);
    let mut m = Mapper::new();
    assert_eq!(
        m.translate(&show, &snapshot(1, 0), "pad", &note(true)),
        vec![Command::WidgetPress { id: A }]
    );
    assert_eq!(
        m.translate(&show, &snapshot(1, 0), "pad", &note(false)),
        vec![Command::WidgetRelease { id: A }]
    );
    assert_eq!(
        m.translate(&show, &snapshot(2, 1), "pad", &note(true)),
        vec![Command::WidgetPress { id: B }]
    );
}

#[test]
fn a_key_held_while_the_page_changes_still_releases_its_widget() {
    let show = show(false);
    let mut m = Mapper::new();
    m.translate(&show, &snapshot(1, 0), "pad", &note(true));
    // Page 1 now: the release goes to the widget that was pressed, and the
    // widget of the new page is not pressed by the release.
    assert_eq!(
        m.translate(&show, &snapshot(2, 1), "pad", &note(false)),
        vec![Command::WidgetRelease { id: A }]
    );
    // And the next press is a fresh press of the new page's widget.
    assert_eq!(
        m.translate(&show, &snapshot(2, 1), "pad", &note(true)),
        vec![Command::WidgetPress { id: B }]
    );
}

#[test]
fn page_buttons_are_mappable_and_fire_on_the_press_only() {
    let show = show(false);
    let mut m = Mapper::new();
    let ev = |on| {
        InputEvent::Midi(MidiEvent::NoteOn {
            channel: 0,
            note: 37,
            velocity: if on { 127 } else { 0 },
        })
    };
    assert_eq!(
        m.translate(&show, &snapshot(1, 0), "pad", &ev(true)),
        vec![Command::FramePageNext { frame: FRAME }]
    );
    assert!(m
        .translate(&show, &snapshot(1, 0), "pad", &ev(false))
        .is_empty());
}

#[test]
fn the_led_follows_the_page_and_nothing_else_is_sent() {
    let show = show(false);
    let p = on_off();
    let at = FeedbackTime::default();
    let mut t = FeedbackTracker::default();
    // Page 0: A is running, B is not; the key shows A (on).
    let mut rt = snapshot(1, 0);
    rt.state.active = vec![ActiveFunction {
        id: FunctionId(1),
        level: 1.0,
        position: None,
        paused: false,
        speed: 1.0,
        playing: Vec::new(),
        shuffle: None,
        pending: false,
    }];
    let first = t.update(&show, &rt, "pad", &p, at, 100);
    assert!(first.contains(&vec![0x90, 36, 127]), "{first:?}");
    assert!(t.update(&show, &rt, "pad", &p, at, 100).is_empty());
    // Page 1: the key shows B (off) — one message, only for that key.
    let mut rt = snapshot(2, 1);
    rt.state.active = vec![ActiveFunction {
        id: FunctionId(1),
        level: 1.0,
        position: None,
        paused: false,
        speed: 1.0,
        playing: Vec::new(),
        shuffle: None,
        pending: false,
    }];
    assert_eq!(
        key36(t.update(&show, &rt, "pad", &p, at, 100)),
        vec![vec![0x90, 36, 0]]
    );
}

#[test]
fn a_control_used_by_both_pages_is_overwritten_without_flicker() {
    let show = show(false);
    let p = on_off();
    let at = FeedbackTime::default();
    let mut t = FeedbackTracker::default();
    let running = |ids: &[u32]| {
        ids.iter()
            .map(|i| ActiveFunction {
                id: FunctionId(*i),
                level: 1.0,
                position: None,
                paused: false,
                speed: 1.0,
                playing: Vec::new(),
                shuffle: None,
                pending: false,
            })
            .collect::<Vec<_>>()
    };
    let mut rt = snapshot(1, 0);
    rt.state.active = running(&[1, 2]);
    t.update(&show, &rt, "pad", &p, at, 100);
    // Both pages' widgets are on: the key stays on, nothing is sent.
    let mut rt = snapshot(2, 1);
    rt.state.active = running(&[1, 2]);
    assert!(key36(t.update(&show, &rt, "pad", &p, at, 100)).is_empty());
}

#[test]
fn a_control_whose_only_widget_is_hidden_goes_dark() {
    let mut show = show(false);
    show.input_mappings = vec![map(1, KEY, InputTarget::Widget { id: A })];
    let p = on_off();
    let at = FeedbackTime::default();
    let mut t = FeedbackTracker::default();
    let mut rt = snapshot(1, 0);
    rt.state.active = vec![ActiveFunction {
        id: FunctionId(1),
        level: 1.0,
        position: None,
        paused: false,
        speed: 1.0,
        playing: Vec::new(),
        shuffle: None,
        pending: false,
    }];
    t.update(&show, &rt, "pad", &p, at, 100);
    let rt = snapshot(2, 1);
    assert_eq!(
        t.update(&show, &rt, "pad", &p, at, 100),
        vec![vec![0x90, 36, 0]]
    );
}

#[test]
fn page_button_leds_light_while_the_frame_can_move() {
    let p = on_off();
    let at = FeedbackTime::default();
    // Not circular: next is lit on page 0, dark on the last page.
    let show1 = show(false);
    let mut t = FeedbackTracker::default();
    let lit = t.update(&show1, &snapshot(1, 0), "pad", &p, at, 100);
    assert!(lit.contains(&vec![0x90, 37, 127]), "{lit:?}");
    assert_eq!(
        t.update(&show1, &snapshot(2, 1), "pad", &p, at, 100)
            .iter()
            .filter(|b| b[1] == 37)
            .cloned()
            .collect::<Vec<_>>(),
        vec![vec![0x90, 37, 0]]
    );
    // Circular: always lit.
    let show2 = show(true);
    let mut t = FeedbackTracker::default();
    t.update(&show2, &snapshot(1, 0), "pad", &p, at, 100);
    assert!(t
        .update(&show2, &snapshot(2, 1), "pad", &p, at, 100)
        .iter()
        .all(|b| b[1] != 37));
}

#[test]
fn a_key_held_is_released_on_the_widget_it_pressed_going_back_a_page() {
    // Pressed on page 1 (B), the page goes back to 0 (A) while held: B is
    // released, and A (never pressed) is not.
    let show = show(false);
    let mut m = Mapper::new();
    assert_eq!(
        m.translate(&show, &snapshot(1, 1), "pad", &note(true)),
        vec![Command::WidgetPress { id: B }]
    );
    assert_eq!(
        m.translate(&show, &snapshot(2, 0), "pad", &note(false)),
        vec![Command::WidgetRelease { id: B }]
    );
}

#[test]
fn the_release_does_not_depend_on_the_order_of_the_mappings() {
    let mut show = show(false);
    show.input_mappings.swap(0, 1);
    let mut m = Mapper::new();
    assert_eq!(
        m.translate(&show, &snapshot(1, 0), "pad", &note(true)),
        vec![Command::WidgetPress { id: A }]
    );
    assert_eq!(
        m.translate(&show, &snapshot(2, 1), "pad", &note(false)),
        vec![Command::WidgetRelease { id: A }]
    );
    // Nothing is left held: the next press and release are plain.
    assert_eq!(
        m.translate(&show, &snapshot(2, 1), "pad", &note(true)),
        vec![Command::WidgetPress { id: B }]
    );
    assert_eq!(
        m.translate(&show, &snapshot(2, 1), "pad", &note(false)),
        vec![Command::WidgetRelease { id: B }]
    );
}

#[test]
fn a_press_that_changes_the_page_does_not_leave_its_widget_held() {
    // The same key presses A, and a page key (another key) moves the page:
    // the original key's release still goes to A.
    let show = show(false);
    let mut m = Mapper::new();
    m.translate(&show, &snapshot(1, 0), "pad", &note(true));
    let next = InputEvent::Midi(MidiEvent::NoteOn {
        channel: 0,
        note: 37,
        velocity: 127,
    });
    assert_eq!(
        m.translate(&show, &snapshot(1, 0), "pad", &next),
        vec![Command::FramePageNext { frame: FRAME }]
    );
    assert_eq!(
        m.translate(&show, &snapshot(2, 1), "pad", &note(false)),
        vec![Command::WidgetRelease { id: A }]
    );
}

#[test]
fn a_key_held_while_the_show_changes_releases_nothing_that_is_gone() {
    let show = show(false);
    let mut m = Mapper::new();
    m.translate(&show, &snapshot(1, 0), "pad", &note(true));
    // Another show without those widgets: no release for ids that are gone,
    // and no stray press or release on the new show either.
    let mut other = Show::new("other");
    other.input_mappings = Vec::new();
    assert!(m
        .translate(&other, &snapshot(2, 0), "pad", &note(false))
        .is_empty());
    assert_eq!(
        m.translate(&show, &snapshot(3, 0), "pad", &note(true)),
        vec![Command::WidgetPress { id: A }]
    );
}

const FADER_CC: InputMessage = InputMessage::MidiCc {
    channel: 0,
    controller: 7,
};

fn fader(id: WidgetId, page: u16, f: u32) -> Widget {
    Widget {
        kind: WidgetKind::Slider {
            mode: SliderMode::Playback,
        },
        ..button(id, page, f)
    }
}

/// A frame of two pages with a fader on each, both on the same CC.
fn fader_show() -> Show {
    let mut show = show(false);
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
            children: vec![fader(A, 0, 1), fader(B, 1, 2)],
        }],
    };
    show.input_mappings = vec![
        map(1, FADER_CC, InputTarget::Widget { id: A }),
        map(2, FADER_CC, InputTarget::Widget { id: B }),
    ];
    show
}

fn cc(value: u8) -> InputEvent {
    InputEvent::Midi(MidiEvent::ControlChange {
        channel: 0,
        controller: 7,
        value,
    })
}

fn with_levels(mut rt: RuntimeSnapshot, levels: &[(u32, f32)]) -> RuntimeSnapshot {
    rt.state.active = levels
        .iter()
        .map(|(f, level)| ActiveFunction {
            id: FunctionId(*f),
            level: *level,
            position: None,
            paused: false,
            speed: 1.0,
            playing: Vec::new(),
            shuffle: None,
            pending: false,
        })
        .collect();
    rt
}

#[test]
fn a_fader_on_another_page_shows_where_the_physical_one_is_until_it_catches_up() {
    let show = fader_show();
    let mut m = Mapper::new();
    // Page 0: the fader at the top drives widget A at full.
    let rt0 = with_levels(snapshot(1, 0), &[(1, 1.0), (2, 0.2)]);
    assert!(!m.translate(&show, &rt0, "pad", &cc(127)).is_empty());
    assert!(m.waiting(&show, &rt0).is_empty());
    // Page 1: widget B is at 0.2 and the fader has not moved: it shows.
    let rt1 = with_levels(snapshot(2, 1), &[(1, 1.0), (2, 0.2)]);
    let w = m.waiting(&show, &rt1);
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].widget, B);
    assert!((w[0].physical - 1.0).abs() < 1e-6);
    // It follows the fader while it travels, without taking effect.
    assert!(m.translate(&show, &rt1, "pad", &cc(100)).is_empty());
    let w = m.waiting(&show, &rt1);
    assert!((w[0].physical - 100.0 / 127.0).abs() < 1e-6);
    // Crossing the widget's value catches it: the ghost goes.
    assert!(!m.translate(&show, &rt1, "pad", &cc(20)).is_empty());
    assert!(m.waiting(&show, &rt1).is_empty());
}

#[test]
fn nothing_is_shown_for_buttons_or_controls_never_touched() {
    let mut m = Mapper::new();
    let rt = with_levels(snapshot(1, 0), &[(1, 0.5)]);
    assert!(m.waiting(&fader_show(), &rt).is_empty());
    let keys = show(false);
    m.translate(&keys, &snapshot(1, 0), "pad", &note(true));
    assert!(m.waiting(&keys, &snapshot(1, 0)).is_empty());
}
