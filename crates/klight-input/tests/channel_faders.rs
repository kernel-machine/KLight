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
use klight_model::vc::{
    ButtonAction, FramePage, SliderMode, VirtualConsole, Widget, WidgetKind, WidgetProps,
};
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
            tilt: 0.0,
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

/// Regression (review of #16): moved at a normal speed, a control sends several
/// messages before the snapshot shows the first of them. Those older values
/// were taken for a change made elsewhere, so the fader let go of the control
/// and only a very slow movement could keep it.
#[test]
fn it_follows_a_control_that_moves_faster_than_the_snapshot() {
    let up: Vec<u8> = (0..=127).step_by(3).collect();
    let down: Vec<u8> = (0..=127).rev().step_by(3).collect();
    for (name, sweep) in [("up", up), ("down", down)] {
        for lag in [1, 3, 10] {
            let mut r = Rig::new(show());
            r.below(0.5, 0.0);
            // The values taken, in order: the snapshot shows them `lag` late.
            let mut sent: Vec<u8> = Vec::new();
            for &value in &sweep {
                let shown = sent
                    .len()
                    .checked_sub(lag)
                    .map_or(FREE, |i| taken(unit(sent[i])));
                let commands = r.send(value, shown);
                // The mapper also looks between two messages.
                assert!(
                    commands.is_empty() || r.waiting(shown).is_empty(),
                    "{name}, lag {lag}, at {value}: a ghost on a caught fader"
                );
                if !sent.is_empty() || !commands.is_empty() {
                    assert_eq!(commands, moved(A, value), "{name}, lag {lag}");
                    sent.push(value);
                }
            }
            assert!(sent.len() > 15, "{name}: caught half way");
        }
    }
}

/// A show where one control drives two faders that are on screen together:
/// the channel fader of the first page and a fader outside the frame.
fn shared_control(second: SliderMode) -> Show {
    const OUTSIDE: WidgetId = WidgetId(3);
    let mut show = show_with(second);
    let frame = &mut show.virtual_console.widgets[0];
    let mut outside = frame.children.pop().unwrap();
    assert_eq!(outside.id, OUTSIDE);
    outside.props.page = 0;
    show.virtual_console.widgets.push(outside);
    show
}

/// Regression (review of #16): the two shared one takeover, so each message
/// compared the control with itself and only a very slow movement, landing
/// right on a value, could take a fader.
#[test]
fn a_control_driving_two_faders_catches_each_one_at_any_speed() {
    for second in [SliderMode::Channel, SliderMode::Playback] {
        let mut r = Rig::new(shared_control(second));
        // The channel fader waits at 0.5; the other one at 0 if it is a
        // playback fader (nothing playing), else at 0.8.
        r.below(0.5, 0.8);
        let other_at = if second == SliderMode::Channel {
            100
        } else {
            0
        };
        let mut a = FREE;
        let mut b = FREE;
        let (mut first, mut other) = (Vec::new(), Vec::new());
        for value in [0, 20, 40, 60, 80, 110, 127] {
            for command in r.send_on(0, value, a, b) {
                let Command::WidgetSetValue { id, value: v } = command else {
                    panic!("{command:?}");
                };
                assert_eq!(v, unit(value));
                if id == A {
                    a = taken(v);
                    first.push(value);
                } else {
                    // A playback fader shows its value as its function's level,
                    // which this snapshot does not carry: it stays at 0.
                    if second == SliderMode::Channel {
                        b = taken(v);
                    }
                    other.push(value);
                }
            }
        }
        assert_eq!(first, vec![80, 110, 127], "{second:?}");
        let caught: Vec<u8> = [0, 20, 40, 60, 80, 110, 127]
            .into_iter()
            .filter(|&v| v >= other_at)
            .collect();
        assert_eq!(other, caught, "{second:?}");
    }
}

#[test]
fn a_shared_control_shows_how_far_it_is_from_the_fader_it_has_not_caught() {
    let mut r = Rig::new(shared_control(SliderMode::Channel));
    r.below(0.0, 0.8);
    assert_eq!(r.send(0, FREE), moved(A, 0));
    assert_eq!(r.send(30, taken(unit(0))), moved(A, 30));
    assert_eq!(
        r.waiting(taken(unit(30))),
        vec![Waiting {
            widget: B,
            physical: unit(30)
        }]
    );
}

#[test]
fn a_shared_control_moved_while_a_fader_is_hidden_must_catch_it_again() {
    let mut r = Rig::new(shared_control(SliderMode::Channel));
    r.below(0.0, 1.0);
    // The fader of the first page is caught at the bottom.
    assert_eq!(r.send(0, FREE), moved(A, 0));
    // On the second page it is hidden, and the control moves to the middle.
    assert_eq!(r.send_on(1, 60, taken(unit(0)), FREE), vec![]);
    // Back: it shows where the control is now, before it moves again.
    let ghosts = r.waiting(taken(unit(0)));
    assert_eq!(
        ghosts.first(),
        Some(&Waiting {
            widget: A,
            physical: unit(60)
        })
    );
    // The fader is still at the bottom, and must not jump.
    assert_eq!(r.send_on(0, 64, taken(unit(0)), FREE), vec![]);
    assert_eq!(r.send_on(0, 0, taken(unit(0)), FREE), moved(A, 0));
}

#[test]
fn faders_of_different_pages_share_the_takeover_of_their_control() {
    let mut show = show_with(SliderMode::Playback);
    show.virtual_console.widgets[0].children[0].kind = WidgetKind::Slider {
        mode: SliderMode::Playback,
    };
    let mut r = Rig::new(show);
    // Nothing plays: both faders are at the bottom, where the control is.
    assert_eq!(r.send_on(0, 0, FREE, FREE), moved(A, 0));
    // On the other page it goes on from there, however fast.
    assert_eq!(r.send_on(1, 40, FREE, FREE), moved(B, 40));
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

/// Regression (review of #16): a takeover was remembered by its place among
/// those of the control, so removing or moving a mapping gave it to another
/// fader.
#[test]
fn a_takeover_stays_with_its_fader_when_the_mappings_change() {
    let remove: fn(&mut Show) = |show| {
        show.input_mappings.remove(0);
    };
    let swap: fn(&mut Show) = |show| show.input_mappings.swap(0, 1);
    for change in [remove, swap] {
        let mut r = Rig::new(shared_control(SliderMode::Channel));
        // The first fader is far up and never caught; the one outside is.
        r.below(1.0, unit(20));
        assert_eq!(r.send_on(0, 0, FREE, FREE), vec![]);
        assert_eq!(r.send_on(0, 30, FREE, FREE), moved(B, 30));
        change(&mut r.show);
        assert_eq!(
            r.send_on(0, 40, FREE, taken(unit(30))),
            moved(B, 40),
            "still caught"
        );
    }
}

#[test]
fn a_mapping_that_was_removed_and_made_again_has_to_catch_up() {
    let mut r = Rig::new(show());
    r.below(0.0, 0.0);
    assert_eq!(r.send(0, FREE), moved(A, 0));
    assert_eq!(r.send(10, taken(unit(0))), moved(A, 10));
    // The control is moved away while it drives nothing.
    let mappings = std::mem::take(&mut r.show.input_mappings);
    assert_eq!(r.send(100, taken(unit(10))), vec![]);
    r.show.input_mappings = mappings;
    assert_eq!(r.send(101, taken(unit(10))), vec![]);
}

// ---------------------------------------------------------------- release

const OUTSIDE: WidgetId = WidgetId(4);

fn note(note: u8) -> InputMessage {
    InputMessage::MidiNote { channel: 0, note }
}

fn key(note: u8, velocity: u8) -> InputEvent {
    InputEvent::Midi(MidiEvent::NoteOn {
        channel: 0,
        note,
        velocity,
    })
}

/// [`show`] with keys on release buttons: 60 on both faders of the frame (one
/// per page), 61 on the first fader and on one outside the frame.
fn release_show() -> Show {
    let mut show = show();
    show.virtual_console
        .widgets
        .push(fader(OUTSIDE, 0, SliderMode::Channel));
    show.input_mappings = [(60, A), (60, B), (61, A), (61, OUTSIDE)]
        .into_iter()
        .zip(1..)
        .map(|((n, fader), id)| InputMapping {
            id: MappingId(id),
            device: "pad".into(),
            message: note(n),
            target: InputTarget::FaderRelease { fader },
        })
        .collect();
    show
}

impl Rig {
    fn event(&mut self, page: u16, event: InputEvent) -> Vec<Command> {
        self.seq += 1;
        let rt = snapshot(self.seq, page, taken(0.5), taken(0.5));
        self.mapper.translate(&self.show, &rt, "pad", &event)
    }
}

fn release(widget: WidgetId) -> Command {
    Command::ReleaseWidgetChannels { widget }
}

#[test]
fn a_key_mapped_to_a_release_button_releases_the_fader_once_per_press() {
    let mut r = Rig::new(release_show());
    assert_eq!(r.event(0, key(60, 127)), vec![release(A)]);
    // Held, then let go: nothing more.
    assert_eq!(r.event(0, key(60, 100)), vec![]);
    assert_eq!(r.event(0, key(60, 0)), vec![]);
    // On the other page the key releases the fader showing there.
    assert_eq!(r.event(1, key(60, 127)), vec![release(B)]);
}

#[test]
fn a_controller_button_sending_a_value_works_as_a_release_key() {
    let mut show = release_show();
    show.input_mappings[0].message = CC;
    let mut r = Rig::new(show);
    assert_eq!(r.event(0, at(127)), vec![release(A)]);
    assert_eq!(r.event(0, at(0)), vec![]);
    assert_eq!(r.event(0, at(127)), vec![release(A)]);
}

#[test]
fn one_key_releases_every_fader_on_screen_it_is_mapped_to() {
    let mut r = Rig::new(release_show());
    assert_eq!(r.event(0, key(61, 127)), vec![release(A), release(OUTSIDE)]);
    assert_eq!(r.event(0, key(61, 0)), vec![]);
    // The first fader is on a page that is not showing.
    assert_eq!(r.event(1, key(61, 127)), vec![release(OUTSIDE)]);
}

/// Regression: the press was counted once per target, so only the first widget
/// of a key mapped to several was pressed.
#[test]
fn one_key_presses_every_button_on_screen_it_is_mapped_to() {
    let mut show = release_show();
    for w in &mut show.virtual_console.widgets {
        if w.id == OUTSIDE {
            w.kind = WidgetKind::Button {
                action: ButtonAction::Toggle,
            };
        }
    }
    let frame = &mut show.virtual_console.widgets[0];
    frame.children[0].kind = WidgetKind::Button {
        action: ButtonAction::Flash,
    };
    show.input_mappings.truncate(0);
    show.input_mappings = [A, OUTSIDE]
        .into_iter()
        .zip(1..)
        .map(|(id, n)| InputMapping {
            id: MappingId(n),
            device: "pad".into(),
            message: note(60),
            target: InputTarget::Widget { id },
        })
        .collect();
    let mut r = Rig::new(show);
    assert_eq!(
        r.event(0, key(60, 127)),
        vec![
            Command::WidgetPress { id: A },
            Command::WidgetPress { id: OUTSIDE }
        ]
    );
    assert_eq!(
        r.event(0, key(60, 0)),
        vec![
            Command::WidgetRelease { id: A },
            Command::WidgetRelease { id: OUTSIDE }
        ]
    );
}

#[test]
fn a_release_key_of_a_slider_that_no_longer_drives_channels_does_nothing() {
    let mut show = release_show();
    show.virtual_console.widgets[0].children[0].kind = WidgetKind::Slider {
        mode: SliderMode::Playback,
    };
    let mut r = Rig::new(show);
    assert_eq!(r.event(0, key(60, 127)), vec![]);
}

/// A position pad (an XY pad bound to a group) holds channels like a channel
/// fader: its release key releases it, and its LED shows it taken.
fn with_position_pad(mut show: Show) -> Show {
    for w in &mut show.virtual_console.widgets {
        if w.id == OUTSIDE {
            w.kind = WidgetKind::XyPad;
            w.props.group = Some(GroupId(1));
        }
    }
    show
}

#[test]
fn a_release_key_of_a_position_pad_releases_it() {
    let mut r = Rig::new(with_position_pad(release_show()));
    assert_eq!(r.event(0, key(61, 127)), vec![release(A), release(OUTSIDE)]);
}

#[test]
fn the_led_of_a_position_pad_release_key_is_on_while_it_is_taken() {
    let mut show = with_position_pad(release_show());
    show.input_mappings = vec![InputMapping {
        id: MappingId(1),
        device: "pad".into(),
        message: CC,
        target: InputTarget::FaderRelease { fader: OUTSIDE },
    }];
    let mut tracker = FeedbackTracker::default();
    let mut update = |seq, pad: Of| {
        let mut rt = snapshot(seq, 0, FREE, FREE);
        rt.state.faders.push(ChannelFader {
            widget: OUTSIDE,
            level: pad.level,
            tilt: 0.0,
            taken: pad.taken,
            releases: pad.releases,
        });
        tracker.update(&show, &rt, "pad", &palette(), FeedbackTime::default(), 100)
    };
    assert_eq!(update(1, FREE), vec![vec![0xB0, 48, 0]]);
    assert_eq!(update(2, taken(0.5)), vec![vec![0xB0, 48, 21]]);
}

#[test]
fn the_led_of_a_release_key_is_on_while_there_is_something_to_release() {
    let mut show = release_show();
    show.input_mappings = vec![InputMapping {
        id: MappingId(1),
        device: "pad".into(),
        message: CC,
        target: InputTarget::FaderRelease { fader: A },
    }];
    let mut tracker = FeedbackTracker::default();
    let mut update = |seq, page, a| {
        tracker.update(
            &show,
            &snapshot(seq, page, a, FREE),
            "pad",
            &palette(),
            FeedbackTime::default(),
            100,
        )
    };
    assert_eq!(update(1, 0, FREE), vec![vec![0xB0, 48, 0]]);
    assert_eq!(update(2, 0, taken(0.5)), vec![vec![0xB0, 48, 21]]);
    assert_eq!(update(3, 0, released(0.5, 1)), vec![vec![0xB0, 48, 0]]);
    // Hidden with its page.
    assert_eq!(update(4, 0, taken(0.5)), vec![vec![0xB0, 48, 21]]);
    assert_eq!(update(5, 1, taken(0.5)), vec![vec![0xB0, 48, 0]]);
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
