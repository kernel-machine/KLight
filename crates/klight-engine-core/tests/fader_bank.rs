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
    paged_bank(1, count, mode, binding)
}

fn paged_bank(pages: u16, count: u16, mode: SliderMode, binding: FaderBankBinding) -> Command {
    Command::AddFaderBank {
        parent: None,
        page: 0,
        x: 40,
        y: 50,
        pages,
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
        vec![("Dim 1", of(DIM1, 0)), ("Dim 2", of(DIM2, 0))]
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
        pages: 1,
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

// ---------------------------------------------------------------- pages

/// The faders of each page of a bank, by label.
fn by_page(frame: &Widget) -> Vec<Vec<String>> {
    let WidgetKind::Frame { pages, .. } = frame.kind else {
        panic!("a bank is a frame");
    };
    (0..pages)
        .map(|page| {
            sliders(frame)
                .iter()
                .filter(|w| w.props.page == page)
                .map(|w| w.props.label.clone())
                .collect()
        })
        .collect()
}

fn release_buttons(frame: &Widget) -> Vec<&Widget> {
    frame
        .children
        .iter()
        .filter(|w| matches!(w.kind, WidgetKind::Button { .. }))
        .collect()
}

fn unbound(pages: u16, count: u16) -> (Engine, Widget) {
    let mut e = engine(test_show());
    ok(
        &mut e,
        1,
        paged_bank(pages, count, SliderMode::Channel, FaderBankBinding::None),
    );
    let frame = only_frame(&e);
    (e, frame)
}

fn inside(frame: &Widget) {
    for w in &frame.children {
        assert!(w.props.x >= 0 && w.props.y >= 0);
        assert!(w.props.x as u32 + w.props.width <= frame.props.width);
        assert!(w.props.y as u32 + w.props.height <= frame.props.height);
    }
}

#[test]
fn the_faders_are_spread_over_the_pages_in_order() {
    let (e, frame) = unbound(2, 10);
    let names =
        |r: std::ops::RangeInclusive<u16>| r.map(|i| format!("Fader {i}")).collect::<Vec<_>>();
    assert_eq!(by_page(&frame), vec![names(1..=5), names(6..=10)]);
    let faders = sliders(&frame);
    // Each page is laid out from the top left, in the same places.
    assert_eq!(
        (faders[5].props.x, faders[5].props.y),
        (faders[0].props.x, faders[0].props.y)
    );
    inside(&frame);
    let mut ids = Vec::new();
    e.show().virtual_console.for_each(&mut |w| ids.push(w.id));
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 13, "the frame, ten faders and two buttons");
    assert_eq!(e.snapshot().undo_depth, 1);
}

#[test]
fn pages_that_do_not_divide_take_one_more_first() {
    let (_, frame) = unbound(4, 10);
    assert_eq!(
        by_page(&frame).iter().map(Vec::len).collect::<Vec<_>>(),
        vec![3, 3, 2, 2]
    );
    let (_, frame) = unbound(4, 32);
    assert!(by_page(&frame).iter().all(|p| p.len() == 8));
    let faders = sliders(&frame);
    assert_eq!(faders[7].props.y, faders[0].props.y, "one row of eight");
}

#[test]
fn a_page_holds_rows_of_eight_and_the_frame_fits_the_fullest() {
    let (_, frame) = unbound(2, 20);
    let faders = sliders(&frame);
    assert!(faders[8].props.y > faders[0].props.y, "a second row");
    assert!(release_buttons(&frame)
        .iter()
        .all(|b| b.props.y > faders[8].props.y));
    inside(&frame);
}

#[test]
fn a_paged_frame_is_wide_enough_for_its_title_and_page_buttons() {
    let (_, frame) = unbound(2, 2);
    assert!(frame.props.width >= 240, "{}", frame.props.width);
    inside(&frame);
}

#[test]
fn every_page_has_a_button_that_releases_the_whole_bank() {
    let (mut e, frame) = unbound(2, 2);
    let buttons = release_buttons(&frame);
    assert_eq!(
        buttons.iter().map(|b| b.props.page).collect::<Vec<_>>(),
        vec![0, 1]
    );
    let faders: Vec<WidgetId> = sliders(&frame).iter().map(|w| w.id).collect();
    let second_button = buttons[1].id;
    let mut console = e.show().virtual_console.clone();
    for (i, w) in console.widgets[0].children.iter_mut().take(2).enumerate() {
        w.props.channel = Some(ChannelBinding::Raw {
            universe: U1,
            address: 300 + i as u16,
        });
    }
    ok(&mut e, 2, Command::SetVirtualConsole { console });
    let move_up = |id| Command::WidgetSetValue { id, value: 1.0 };
    ok(&mut e, 3, move_up(faders[0]));
    ok(&mut e, 4, Command::FramePageNext { frame: frame.id });
    ok(&mut e, 5, move_up(faders[1]));
    ok(&mut e, 6, Command::WidgetPress { id: second_button });
    e.tick(6);
    assert!(e.snapshot().state.channels.is_empty());
}

#[test]
fn learning_each_page_maps_the_same_controls_without_warnings() {
    let (mut e, frame) = unbound(2, 4);
    let faders: Vec<WidgetId> = sliders(&frame).iter().map(|w| w.id).collect();
    ok(&mut e, 2, learn(frame.id, cc(48)));
    ok(&mut e, 3, Command::FramePageNext { frame: frame.id });
    let outcome = ok(&mut e, 4, learn(frame.id, cc(48)));
    assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
    assert_eq!(
        mapped(&e),
        vec![
            (cc(48), on(faders[0])),
            (cc(49), on(faders[1])),
            (cc(48), on(faders[2])),
            (cc(49), on(faders[3])),
        ]
    );
}

#[test]
fn a_bank_with_an_empty_page_or_none_is_refused() {
    let mut e = engine(test_show());
    for (pages, count) in [(0, 2), (3, 2)] {
        assert!(matches!(
            err(
                &mut e,
                1,
                paged_bank(pages, count, SliderMode::Channel, FaderBankBinding::None)
            ),
            CommandError::InvalidValue { .. }
        ));
    }
    assert!(e.show().virtual_console.widgets.is_empty());
}

// ---------------------------------------------------------------- names

fn names_of(show: Show, count: u16, binding: FaderBankBinding) -> (String, Vec<String>) {
    let mut e = engine(show);
    ok(&mut e, 1, channel_bank(count, binding));
    let frame = only_frame(&e);
    let faders = sliders(&frame)
        .iter()
        .map(|w| w.props.label.clone())
        .collect();
    (frame.props.label.clone(), faders)
}

fn group_of(group: GroupId, attribute: Attribute) -> FaderBankBinding {
    FaderBankBinding::Group {
        group,
        attribute,
        index: 0,
    }
}

#[test]
fn a_bank_on_a_group_is_named_after_the_channel_and_its_faders_after_the_lights() {
    let (frame, faders) = names_of(test_show(), 2, group_of(G_SPOTS, Attribute::Shutter));
    assert_eq!(frame, "Shutter");
    assert_eq!(faders, ["Spot 1", "Spot 2"]);
}

#[test]
fn heads_of_one_light_are_told_apart_and_differing_channel_names_give_the_attribute() {
    let (frame, faders) = names_of(test_show(), 4, group_of(G_PIXELS, Attribute::Red));
    // The channels are "Red 1" to "Red 4": what they share is the attribute.
    assert_eq!(frame, "Red");
    assert_eq!(faders, ["Bar · 1", "Bar · 2", "Bar · 3", "Bar · 4"]);
}

#[test]
fn a_bank_on_a_fixture_is_named_after_it_and_its_faders_after_the_channels() {
    let binding = FaderBankBinding::Fixture {
        fixture: SPOT1,
        first_channel: 0,
    };
    let (frame, faders) = names_of(test_show(), 3, binding);
    assert_eq!(frame, "Spot 1");
    assert_eq!(faders, ["Pan", "Tilt", "Color Wheel"]);
}

#[test]
fn channels_with_the_same_name_are_told_apart_by_their_place() {
    let mut show = test_show();
    for d in &mut show.definitions {
        for c in &mut d.channels {
            if c.name == "Gobo Wheel" {
                c.name = "Color Wheel".into();
            }
        }
    }
    // The mode names its channels by index, so renaming is enough.
    let binding = FaderBankBinding::Fixture {
        fixture: SPOT1,
        first_channel: 2,
    };
    let (_, faders) = names_of(show, 3, binding);
    assert_eq!(faders, ["Tilt", "Color Wheel (5)", "Color Wheel (6)"]);
}

#[test]
fn a_bank_of_functions_names_each_fader_after_its_function() {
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
            SliderMode::Playback,
            FaderBankBinding::Functions {
                functions: vec![FunctionId(2), FunctionId(1)],
            },
        ),
    );
    let frame = only_frame(&e);
    assert_eq!(frame.props.label, "Fader bank");
    assert_eq!(by_page(&frame), vec![vec!["scene 2", "scene 1"]]);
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

/// Review of #16: "mapped elsewhere" did not say where, and every fader of the
/// console was called "Fader".
#[test]
fn the_warning_of_a_bank_says_what_the_control_drives_and_where() {
    let (mut e, frame) = unbound(2, 4);
    let faders: Vec<WidgetId> = sliders(&frame).iter().map(|w| w.id).collect();
    let mut console = e.show().virtual_console.clone();
    // Another frame, on screen with the bank, holding a fader.
    let mut other = console.widgets[0].clone();
    other.id = WidgetId(100);
    other.props.label = "Solo".into();
    other.children.truncate(1);
    other.children[0].id = WidgetId(101);
    console.widgets.push(other);
    ok(&mut e, 2, Command::SetVirtualConsole { console });
    let mapping = |id, message, target| InputMapping {
        id: MappingId(id),
        device: "pad".into(),
        message,
        target,
    };
    ok(
        &mut e,
        3,
        Command::SetInputMappings {
            mappings: vec![
                mapping(1, cc(48), on(WidgetId(101))),
                mapping(2, cc(48), InputTarget::GrandMaster),
                // On the other page of the bank: never on screen together.
                mapping(3, cc(49), on(faders[2])),
            ],
        },
    );
    let outcome = ok(&mut e, 4, learn(frame.id, cc(48)));
    assert_eq!(
        outcome.warnings,
        vec![
            r#"controller 48 on pad is also mapped to Widget "Fader 1" (in "Solo", page 1), Grand master"#
        ]
    );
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
