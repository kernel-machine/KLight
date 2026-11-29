//! Controllers and channel faders: soft takeover against the value below the
//! fader while it is not taken, and LEDs that are on only while it is.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use klight_input::feedback::{ControllerProfile, FeedbackTime, FeedbackTracker};
use klight_input::mapping::{InputEvent, Mapper, Waiting};
use klight_input::midi::MidiEvent;
use klight_model::input_map::{InputMapping, InputMessage, InputTarget};
use klight_model::runtime::ChannelFader;
use klight_model::vc::{FramePage, SliderMode, VirtualConsole, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const FRAME: WidgetId = WidgetId(1);
const A: WidgetId = WidgetId(2); // page 0
const B: WidgetId = WidgetId(3); // page 1
const CC: InputMessage = InputMessage::MidiCc {
    channel: 0,
    controller: 48,
};

fn fader(id: WidgetId, page: u16, mode: SliderMode) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Slider { mode },
        props: WidgetProps {
            page,
            color: Some(Rgb8::new(0, 255, 0)),
            ..WidgetProps::default()
        },
        function: None,
        children: Vec::new(),
    }
}

/// Two pages with a fader each, both on the same controller.
fn show_with(second: SliderMode) -> Show {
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
            children: vec![fader(A, 0, SliderMode::Channel), fader(B, 1, second)],
        }],
    };
    show.input_mappings = [A, B]
        .into_iter()
        .enumerate()
        .map(|(i, id)| InputMapping {
            id: MappingId(i as u32 + 1),
            device: "pad".into(),
            message: CC,
            target: InputTarget::Widget { id },
        })
        .collect();
    show
}

fn show() -> Show {
    show_with(SliderMode::Channel)
}

#[derive(Clone, Copy)]
struct Of {
    taken: bool,
    level: f32,
    releases: u32,
}

const FREE: Of = Of {
    taken: false,
    level: 0.0,
    releases: 0,
};

fn taken(level: f32) -> Of {
    Of {
        taken: true,
        level,
        releases: 0,
    }
}

fn released(level: f32, releases: u32) -> Of {
    Of {
        taken: false,
        level,
        releases,
    }
}

fn snapshot(seq: u64, page: u16, a: Of, b: Of) -> RuntimeSnapshot {
    let mut rt = RuntimeSnapshot {
        seq,
        ..RuntimeSnapshot::default()
    };
    rt.state.frame_pages = vec![FramePage { frame: FRAME, page }];
    rt.state.faders = [(A, a), (B, b)]
        .map(|(widget, f)| ChannelFader {
            widget,
            level: f.level,
            taken: f.taken,
            releases: f.releases,
        })
        .to_vec();
    rt
}

fn at(value: u8) -> InputEvent {
    InputEvent::Midi(MidiEvent::ControlChange {
        channel: 0,
        controller: 48,
        value,
    })
}

fn unit(value: u8) -> f32 {
    f32::from(value) / 127.0
}

struct Rig {
    show: Show,
    mapper: Mapper,
    seq: u64,
}

impl Rig {
    fn new(show: Show) -> Self {
        Self {
            show,
            mapper: Mapper::new(),
            seq: 0,
        }
    }

    /// The values below the two faders, as the core publishes them.
    fn below(&mut self, a: f32, b: f32) {
        self.mapper.set_fader_levels(vec![(A, a), (B, b)]);
    }

    fn send(&mut self, value: u8, a: Of) -> Vec<Command> {
        self.send_on(0, value, a, FREE)
    }

    fn send_on(&mut self, page: u16, value: u8, a: Of, b: Of) -> Vec<Command> {
        self.seq += 1;
        let rt = snapshot(self.seq, page, a, b);
        self.mapper.translate(&self.show, &rt, "pad", &at(value))
    }

    fn waiting(&mut self, a: Of) -> Vec<Waiting> {
        self.seq += 1;
        let rt = snapshot(self.seq, 0, a, FREE);
        self.mapper.waiting(&self.show, &rt)
    }
}

fn moved(id: WidgetId, value: u8) -> Vec<Command> {
    vec![Command::WidgetSetValue {
        id,
        value: unit(value),
    }]
}

#[test]
fn a_fader_not_taken_is_caught_at_the_value_below() {
    let mut r = Rig::new(show());
    r.below(0.5, 0.0);
    assert_eq!(r.send(0, FREE), vec![]);
    assert_eq!(r.send(30, FREE), vec![]);
    assert_eq!(
        r.waiting(FREE),
        vec![Waiting {
            widget: A,
            physical: unit(30)
        }]
    );
    assert_eq!(r.send(80, FREE), moved(A, 80), "crossed it");
    assert_eq!(r.waiting(taken(unit(80))), vec![]);
}

#[test]
fn it_stays_engaged_while_the_snapshot_lags_and_the_value_below_moves() {
    let mut r = Rig::new(show());
    r.below(0.0, 0.0);
    assert_eq!(r.send(0, FREE), moved(A, 0));
    // Not shown as taken yet, and an effect below has moved on.
    r.below(0.7, 0.0);
    assert_eq!(r.send(5, FREE), moved(A, 5));
    assert_eq!(r.send(10, taken(unit(0))), moved(A, 10));
    assert_eq!(r.send(20, taken(unit(10))), moved(A, 20));
}

#[test]
fn after_a_release_the_control_must_reach_the_value_of_the_channel_again() {
    let mut r = Rig::new(show());
    r.below(0.0, 0.0);
    // A sweep from the bottom to the top.
    let mut last = FREE;
    for v in 0..=127 {
        assert_eq!(r.send(v, last), moved(A, v));
        last = taken(unit(v));
    }
    // Released: the channel is back at 0, the control still at the top. The
    // value below is one the control has sent: that is not catching it.
    let free = released(1.0, 1);
    assert_eq!(
        r.waiting(free),
        vec![Waiting {
            widget: A,
            physical: 1.0
        }]
    );
    assert_eq!(r.send(126, free), vec![]);
    assert_eq!(r.send(60, free), vec![]);
    assert_eq!(r.send(0, free), moved(A, 0), "at the value below");
    // Still lagging after taking it again.
    assert_eq!(r.send(4, free), moved(A, 4));
}

#[test]
fn a_fader_moved_elsewhere_must_be_caught_at_its_own_value() {
    let mut r = Rig::new(show());
    r.below(0.0, 0.0);
    assert_eq!(r.send(0, FREE), moved(A, 0));
    assert_eq!(r.send(1, taken(unit(0))), moved(A, 1));
    // The UI drags it to the top.
    assert_eq!(r.send(2, taken(1.0)), vec![]);
    assert_eq!(r.send(127, taken(1.0)), moved(A, 127));
}

#[test]
fn a_page_change_makes_the_control_catch_the_other_fader() {
    for second in [SliderMode::Channel, SliderMode::Playback] {
        let mut r = Rig::new(show_with(second));
        r.below(0.0, 0.5);
        assert_eq!(r.send(0, FREE), moved(A, 0));
        let a = taken(0.0);
        assert_eq!(
            r.send_on(1, 1, a, FREE).len(),
            usize::from(second == SliderMode::Playback)
        );
        // And back: the first fader is still taken, at 0.
        assert_eq!(r.send_on(0, 100, a, FREE), vec![], "{second:?}");
        assert_eq!(r.send_on(0, 0, a, FREE), moved(A, 0));
    }
}

#[test]
fn a_control_back_from_a_playback_fader_does_not_grab_a_channel() {
    let mut r = Rig::new(show_with(SliderMode::Playback));
    r.below(0.9, 0.0);
    // Engaged on the playback fader of the second page (at 0).
    assert_eq!(r.send_on(1, 0, FREE, FREE), moved(B, 0));
    assert_eq!(r.send_on(0, 3, FREE, FREE), vec![]);
}

#[test]
fn back_on_a_playback_fader_the_cursor_shows_it_has_to_be_caught() {
    let mut r = Rig::new(show_with(SliderMode::Playback));
    r.below(0.0, 0.0);
    // From the bottom, where the playback fader of page 2 is too, to the middle.
    assert_eq!(r.send(0, FREE), moved(A, 0));
    assert_eq!(r.send(64, taken(unit(0))), moved(A, 64));
    r.seq += 1;
    let rt = snapshot(r.seq, 1, taken(unit(64)), FREE);
    assert_eq!(
        r.mapper.waiting(&r.show, &rt),
        vec![Waiting {
            widget: B,
            physical: unit(64)
        }]
    );
}

#[test]
fn a_fader_that_went_away_and_came_back_must_be_caught_again() {
    let mut r = Rig::new(show());
    r.below(0.0, 0.0);
    assert_eq!(r.send(0, FREE), moved(A, 0));
    // Deleted (the mapper looks at the console all the time), then undone:
    // the new fader counts its releases from the start again.
    r.seq += 1;
    let mut without = snapshot(r.seq, 0, FREE, FREE);
    without.state.faders.clear();
    r.mapper.waiting(&r.show, &without);
    r.below(0.9, 0.0);
    assert_eq!(r.send(3, FREE), vec![]);
}

// ---------------------------------------------------------------- LEDs

fn palette() -> ControllerProfile {
    ControllerProfile::from_toml(
        r##"name = "pal"
kind = "palette"
inactive_brightness = 0.5
colors = [ { value = 0, color = "#000000" }, { value = 19, color = "#008000" }, { value = 21, color = "#00ff00" } ]
"##,
    )
    .unwrap()
}

#[test]
fn the_led_shows_the_color_while_taken_and_is_off_otherwise() {
    let show = show();
    let mut tracker = FeedbackTracker::default();
    let mut update = |seq, a| {
        tracker.update(
            &show,
            &snapshot(seq, 0, a, FREE),
            "pad",
            &palette(),
            FeedbackTime::default(),
            100,
        )
    };
    // Off, not the dim color of an inactive widget.
    assert_eq!(update(1, FREE), vec![vec![0xB0, 48, 0]]);
    assert_eq!(update(2, taken(0.5)), vec![vec![0xB0, 48, 21]]);
    assert_eq!(update(3, released(0.5, 1)), vec![vec![0xB0, 48, 0]]);
}
