//! Previous, Next, Pause and Stop of a cue list widget on a controller (SPEC §7.6,
//! *Cue list widget*): one command per press, on the widget's function.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use klight_input::feedback::{ControllerProfile, FeedbackTime, FeedbackTracker};
use klight_input::mapping::{InputEvent, Mapper};
use klight_input::midi::MidiEvent;
use klight_model::input_map::{InputMapping, InputMessage, InputTarget, StepControl};
use klight_model::runtime::ActiveFunction;
use klight_model::vc::{VirtualConsole, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const LIST: WidgetId = WidgetId(1);
const CHASER: FunctionId = FunctionId(10);
const PREV: u8 = 40;
const NEXT: u8 = 41;
const STOP: u8 = 42;
const WHOLE: u8 = 43;
const PAUSE: u8 = 44;

fn key(note: u8) -> InputMessage {
    InputMessage::MidiNote { channel: 0, note }
}

fn map(id: u32, note: u8, target: InputTarget) -> InputMapping {
    InputMapping {
        id: MappingId(id),
        device: "pad".into(),
        message: key(note),
        target,
    }
}

fn show() -> Show {
    let mut show = Show::new("t");
    show.functions.push(Function {
        id: CHASER,
        folder: None,
        name: "container".into(),
        kind: FunctionKind::Chaser(Chaser::default()),
    });
    show.virtual_console = VirtualConsole {
        widgets: vec![Widget {
            id: LIST,
            kind: WidgetKind::CueList,
            props: WidgetProps::default(),
            function: Some(CHASER),
            children: Vec::new(),
        }],
    };
    let step = |control| InputTarget::StepList {
        widget: LIST,
        control,
    };
    show.input_mappings = vec![
        map(1, PREV, step(StepControl::Previous)),
        map(2, NEXT, step(StepControl::Next)),
        map(3, STOP, step(StepControl::Stop)),
        map(5, PAUSE, step(StepControl::Pause)),
        // The old mapping of the whole widget keeps meaning Next.
        map(4, WHOLE, InputTarget::Widget { id: LIST }),
    ];
    show
}

fn running(pending: bool) -> RuntimeSnapshot {
    let mut rt = RuntimeSnapshot::default();
    rt.state.active = vec![ActiveFunction {
        id: CHASER,
        level: 1.0,
        position: Some(0),
        paused: false,
        speed: 1.0,
        playing: Vec::new(),
        shuffle: None,
        pending,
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

#[test]
fn each_key_sends_one_command_on_the_press_and_none_on_the_release() {
    let show = show();
    let mut m = Mapper::default();
    let rt = running(false);
    for (n, want) in [
        (
            NEXT,
            Command::StepFunction {
                id: CHASER,
                forward: true,
            },
        ),
        (
            PREV,
            Command::StepFunction {
                id: CHASER,
                forward: false,
            },
        ),
        (PAUSE, Command::CuePause { id: CHASER }),
        (STOP, Command::StopFunction { id: CHASER }),
    ] {
        assert_eq!(m.translate(&show, &rt, "pad", &note(n, true)), vec![want]);
        assert!(m.translate(&show, &rt, "pad", &note(n, false)).is_empty());
    }
}

#[test]
fn a_mapping_of_the_whole_widget_still_presses_it() {
    let show = show();
    let mut m = Mapper::default();
    assert_eq!(
        m.translate(&show, &running(false), "pad", &note(WHOLE, true)),
        vec![Command::WidgetPress { id: LIST }]
    );
}

#[test]
fn next_blinks_while_a_change_waits_and_stop_is_lit_while_it_runs() {
    let show = show();
    let p = ControllerProfile::from_toml("name = \"x\"\nkind = \"on_off\"\n").unwrap();
    let mut t = FeedbackTracker::default();
    // Idle: Next and Previous dark, Stop lit.
    let at = FeedbackTime::default();
    let idle = t.update(&show, &running(false), "pad", &p, at, 100);
    assert!(idle.contains(&vec![0x90, STOP, 127]), "{idle:?}");
    assert!(idle.contains(&vec![0x90, NEXT, 0]), "{idle:?}");
    // Armed: it blinks (here at a moment of the beat where it is on).
    let mut rt = running(true);
    rt.seq = 1;
    let on = FeedbackTime {
        blink_on: true,
        beat: 0.0,
    };
    let armed = t.update(&show, &rt, "pad", &p, on, 100);
    assert!(armed.contains(&vec![0x90, NEXT, 127]), "{armed:?}");
    // Only Next blinks, as on the widget.
    assert!(!armed.contains(&vec![0x90, PREV, 127]), "{armed:?}");
    // Stopped: Stop goes dark.
    let stopped = RuntimeSnapshot {
        seq: 2,
        ..RuntimeSnapshot::default()
    };
    let dark = t.update(&show, &stopped, "pad", &p, at, 100);
    assert!(dark.contains(&vec![0x90, STOP, 0]), "{dark:?}");
}
