//! Fader banks: a frame of bound sliders created in one step, and one MIDI
//! learn for the whole row.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::faders::{bank_capacity, channel_choices};
use klight_engine_core::Engine;
use klight_model::input_map::{InputMapping, InputMessage, InputTarget};
use klight_model::vc::{
    ButtonAction, ChannelBinding, FaderBankBinding, SliderMode, Widget, WidgetKind,
};
use klight_model::*;

fn bank(count: u16, mode: SliderMode, binding: FaderBankBinding) -> Command {
    Command::AddFaderBank {
        parent: None,
        page: 0,
        x: 40,
        y: 50,
        count,
        width: 70,
        height: 220,
        mode,
        binding,
    }
}

fn channel_bank(count: u16, binding: FaderBankBinding) -> Command {
    bank(count, SliderMode::Channel, binding)
}

fn dimmers() -> FaderBankBinding {
    FaderBankBinding::Group {
        group: G_DIMMERS,
        attribute: Attribute::Dimmer,
        index: 0,
    }
}

fn only_frame(e: &Engine) -> Widget {
    assert_eq!(e.show().virtual_console.widgets.len(), 1);
    e.show().virtual_console.widgets[0].clone()
}

fn sliders(frame: &Widget) -> Vec<&Widget> {
    frame
        .children
        .iter()
        .filter(|w| matches!(w.kind, WidgetKind::Slider { .. }))
        .collect()
}

fn of(fixture: FixtureId, channel: u16) -> Option<ChannelBinding> {
    Some(ChannelBinding::FixtureChannel { fixture, channel })
}

#[test]
fn a_bank_on_a_group_is_a_frame_of_bound_faders_and_a_release_button() {
    let mut e = engine(test_show());
    ok(&mut e, 1, channel_bank(2, dimmers()));
    let frame = only_frame(&e);
    assert!(matches!(frame.kind, WidgetKind::Frame { pages: 1, .. }));
    assert_eq!((frame.props.x, frame.props.y), (40, 50));
    let faders = sliders(&frame);
    assert_eq!(
        faders
            .iter()
            .map(|w| (w.props.label.as_str(), w.props.channel))
            .collect::<Vec<_>>(),
        vec![("Fader 1", of(DIM1, 0)), ("Fader 2", of(DIM2, 0))]
    );
    for w in &faders {
        assert_eq!((w.props.width, w.props.height), (70, 220));
        assert!(w.is_channel_fader());
    }
    assert!(faders[0].props.x + 70 <= faders[1].props.x, "side by side");
    let release = frame
        .children
        .iter()
        .find(|w| {
            matches!(
                w.kind,
                WidgetKind::Button {
                    action: ButtonAction::ReleaseBank
                }
            )
        })
        .expect("a release button");
    // Everything is inside the frame.
    for w in &frame.children {
        assert!(w.props.x >= 0 && w.props.y >= 0);
        assert!(w.props.x as u32 + w.props.width <= frame.props.width);
        assert!(w.props.y as u32 + w.props.height <= frame.props.height);
    }
    // Ids are unique.
    let mut ids = Vec::new();
    e.show().virtual_console.for_each(&mut |w| ids.push(w.id));
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 4);
    // And it works: fader 2 drives the second dimmer, the button releases it.
    let (second, release) = (faders[1].id, release.id);
    ok(
        &mut e,
        2,
        Command::WidgetSetValue {
            id: second,
            value: 1.0,
        },
    );
    e.tick(2);
    assert_eq!((dmx(&e, 1), dmx(&e, 2)), (0, 255));
    ok(&mut e, 3, Command::WidgetPress { id: release });
    e.tick(3);
    assert_eq!(dmx(&e, 2), 0);
}

#[test]
fn a_bank_is_one_undo_step() {
    let mut e = engine(test_show());
    ok(&mut e, 1, channel_bank(2, dimmers()));
    assert_eq!(e.snapshot().undo_depth, 1);
    ok(&mut e, 2, Command::Undo);
    assert!(e.show().virtual_console.widgets.is_empty());
}

#[test]
fn a_bank_on_a_fixture_takes_consecutive_channels_a_pair_once() {
    let mut e = engine(test_show());
    ok(
        &mut e,
        1,
        channel_bank(
            3,
            FaderBankBinding::Fixture {
                fixture: SPOT1,
                first_channel: 0,
            },
        ),
    );
    let frame = only_frame(&e);
    assert_eq!(
        sliders(&frame)
            .iter()
            .map(|w| w.props.channel)
            .collect::<Vec<_>>(),
        vec![of(SPOT1, 0), of(SPOT1, 2), of(SPOT1, 4)]
    );
}

#[test]
fn a_bank_wraps_after_eight_faders() {
    let mut e = engine(test_show());
    ok(&mut e, 1, channel_bank(10, FaderBankBinding::None));
    let frame = only_frame(&e);
    let faders = sliders(&frame);
    assert_eq!(faders.len(), 10);
    assert_eq!(faders[7].props.y, faders[0].props.y);
    assert!(faders[8].props.y >= faders[0].props.y + 220);
    assert_eq!(faders[8].props.x, faders[0].props.x);
    assert!(faders.iter().all(|w| w.props.channel.is_none()));
}

#[test]
fn a_playback_bank_binds_the_functions_and_has_no_release_button() {
    let mut e = engine(test_show());
    for id in [1, 2] {
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: scene(id, Vec::new(), 0),
            },
        );
    }
    ok(
        &mut e,
        1,
        bank(
            2,
            SliderMode::Submaster,
            FaderBankBinding::Functions {
                functions: vec![FunctionId(2), FunctionId(1)],
            },
        ),
    );
    let frame = only_frame(&e);
    assert_eq!(frame.children.len(), 2);
    assert_eq!(
        frame
            .children
            .iter()
            .map(|w| w.function)
            .collect::<Vec<_>>(),
        vec![Some(FunctionId(2)), Some(FunctionId(1))]
    );
}

#[test]
fn a_bank_goes_on_a_page_of_a_frame() {
    let mut e = engine(test_show());
    ok(&mut e, 1, channel_bank(1, FaderBankBinding::None));
    let mut console = e.show().virtual_console.clone();
    console.widgets[0].kind = WidgetKind::Frame {
        pages: 2,
        circular: false,
        page_names: Vec::new(),
    };
    let parent = console.widgets[0].id;
    ok(&mut e, 2, Command::SetVirtualConsole { console });
    let add = |parent, page| Command::AddFaderBank {
        parent: Some(parent),
        page,
        x: 0,
        y: 24,
        count: 2,
        width: 70,
        height: 200,
        mode: SliderMode::Channel,
        binding: dimmers(),
    };
    ok(&mut e, 3, add(parent, 1));
    let outer = e.show().virtual_console.widgets[0].clone();
    let inner = outer.children.last().unwrap();
    assert_eq!(inner.props.page, 1);
    assert_eq!(sliders(inner).len(), 2);
    for refused in [add(parent, 2), add(WidgetId(999), 0)] {
        assert!(e.apply(4, ui(0, refused)).result.is_err());
    }
    let button = inner.children.last().unwrap().id;
    assert!(e.apply(5, ui(0, add(button, 0))).result.is_err());
}

#[test]
fn a_bank_that_cannot_be_bound_is_refused() {
    let mut e = engine(test_show());
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: scene(1, Vec::new(), 0),
        },
    );
    let spot = |first_channel| FaderBankBinding::Fixture {
        fixture: SPOT1,
        first_channel,
    };
    let functions = |ids: &[u32]| FaderBankBinding::Functions {
        functions: ids.iter().map(|&i| FunctionId(i)).collect(),
    };
    for command in [
        channel_bank(0, FaderBankBinding::None),
        channel_bank(65, FaderBankBinding::None),
        channel_bank(3, dimmers()),
        channel_bank(2, spot(10)),
        channel_bank(1, spot(11)),
        channel_bank(
            1,
            FaderBankBinding::Group {
                group: G_DIMMERS,
                attribute: Attribute::Pan,
                index: 0,
            },
        ),
        channel_bank(
            1,
            FaderBankBinding::Group {
                group: GroupId(99),
                attribute: Attribute::Dimmer,
                index: 0,
            },
        ),
        channel_bank(1, functions(&[1])),
        bank(1, SliderMode::Playback, dimmers()),
        bank(1, SliderMode::Playback, functions(&[9])),
        bank(2, SliderMode::Playback, functions(&[1])),
    ] {
        assert!(
            matches!(
                e.apply(1, ui(0, command.clone())).result,
                Err(CommandError::InvalidValue { .. })
            ),
            "{command:?}"
        );
    }
    assert!(e.show().virtual_console.widgets.is_empty());
}

#[test]
fn a_bank_is_refused_in_show_mode() {
    let mut e = engine(test_show());
    ok(
        &mut e,
        0,
        Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        },
    );
    assert_eq!(
        err(&mut e, 1, channel_bank(2, dimmers())),
        CommandError::ShowModeLocked
    );
}

#[test]
fn the_core_tells_how_many_faders_a_binding_can_fill() {
    let e = engine(test_show());
    let capacity = |binding| bank_capacity(e.show(), e.compiled(), &binding);
    assert_eq!(capacity(FaderBankBinding::None), 64);
    assert_eq!(capacity(dimmers()), 2);
    assert_eq!(
        capacity(FaderBankBinding::Fixture {
            fixture: SPOT1,
            first_channel: 4,
        }),
        7
    );
    let choices = channel_choices(e.show(), e.compiled(), G_DIMMERS);
    assert_eq!(
        choices
            .iter()
            .map(|c| (c.attribute, c.index, c.lights))
            .collect::<Vec<_>>(),
        vec![(Attribute::Dimmer, 0, 2)]
    );
}

// ---------------------------------------------------------------- learn

fn cc(controller: u8) -> InputMessage {
    InputMessage::MidiCc {
        channel: 2,
        controller,
    }
}

fn learn(widget: WidgetId, message: InputMessage) -> Command {
    Command::MapFaderBank {
        widget,
        device: "pad".into(),
        message,
    }
}

fn mapped(e: &Engine) -> Vec<(InputMessage, InputTarget)> {
    e.show()
        .input_mappings
        .iter()
        .map(|m| (m.message.clone(), m.target.clone()))
        .collect()
}

/// A bank of three unbound faders; the frame and its sliders.
fn three_faders() -> (Engine, WidgetId, Vec<WidgetId>) {
    let mut e = engine(test_show());
    ok(&mut e, 1, channel_bank(3, FaderBankBinding::None));
    let frame = only_frame(&e);
    let ids = sliders(&frame).iter().map(|w| w.id).collect();
    (e, frame.id, ids)
}

fn on(id: WidgetId) -> InputTarget {
    InputTarget::Widget { id }
}

#[test]
fn learning_a_bank_maps_consecutive_controls_to_its_faders() {
    let (mut e, frame, ids) = three_faders();
    ok(&mut e, 2, learn(frame, cc(48)));
    assert_eq!(
        mapped(&e),
        vec![
            (cc(48), on(ids[0])),
            (cc(49), on(ids[1])),
            (cc(50), on(ids[2])),
        ]
    );
    assert_eq!(e.snapshot().undo_depth, 2);
    // Learning again from the second fader replaces what those had.
    ok(&mut e, 3, learn(ids[1], cc(10)));
    assert_eq!(
        mapped(&e),
        vec![
            (cc(48), on(ids[0])),
            (cc(10), on(ids[1])),
            (cc(11), on(ids[2])),
        ]
    );
    let mut mapping_ids: Vec<_> = e.show().input_mappings.iter().map(|m| m.id).collect();
    mapping_ids.dedup();
    assert_eq!(mapping_ids.len(), 3);
}

#[test]
fn learning_a_bank_works_with_notes_and_keeps_other_devices() {
    let (mut e, frame, ids) = three_faders();
    let other = InputMapping {
        id: MappingId(9),
        device: "other".into(),
        message: cc(1),
        target: on(ids[0]),
    };
    ok(
        &mut e,
        2,
        Command::SetInputMappings {
            mappings: vec![other.clone()],
        },
    );
    let note = |note| InputMessage::MidiNote { channel: 0, note };
    ok(&mut e, 3, learn(frame, note(60)));
    assert_eq!(e.show().input_mappings[0], other);
    assert_eq!(mapped(&e)[3], (note(62), on(ids[2])));
}

#[test]
fn learning_a_bank_warns_about_controls_used_elsewhere() {
    let (mut e, frame, _) = three_faders();
    ok(
        &mut e,
        2,
        Command::SetInputMappings {
            mappings: vec![InputMapping {
                id: MappingId(1),
                device: "pad".into(),
                message: cc(49),
                target: InputTarget::GrandMaster,
            }],
        },
    );
    let outcome = ok(&mut e, 3, learn(frame, cc(48)));
    assert!(
        outcome.warnings.iter().any(|w| w.contains("49")),
        "{:?}",
        outcome.warnings
    );
    assert_eq!(e.show().input_mappings.len(), 4);
}

#[test]
fn learning_a_bank_beyond_the_last_control_or_with_osc_is_refused() {
    let (mut e, frame, _) = three_faders();
    for message in [
        cc(126),
        InputMessage::Osc {
            path: "/fader".into(),
        },
    ] {
        assert!(matches!(
            err(&mut e, 2, learn(frame, message)),
            CommandError::InvalidValue { .. }
        ));
    }
    ok(&mut e, 3, learn(frame, cc(125)));
}
