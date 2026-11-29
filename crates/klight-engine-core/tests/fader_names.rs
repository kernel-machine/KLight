//! A slider says what it moves: the core names it when an edit changes its
//! binding, function or mode, unless the operator chose its label.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::vc::{
    ButtonAction, ChannelBinding, FaderBankBinding, SliderMode, VirtualConsole, Widget, WidgetKind,
    WidgetProps,
};
use klight_model::*;

const ID: WidgetId = WidgetId(1);

fn widget(kind: WidgetKind, label: &str) -> Widget {
    Widget {
        id: ID,
        kind,
        props: WidgetProps {
            label: label.into(),
            ..WidgetProps::default()
        },
        function: None,
        children: Vec::new(),
    }
}

fn slider(mode: SliderMode, label: &str) -> Widget {
    widget(WidgetKind::Slider { mode }, label)
}

/// An engine with two scenes and one new channel slider, as the console adds it.
fn with_slider() -> Engine {
    let mut e = engine(test_show());
    for (id, name) in [(1, "Warm wash"), (2, "Strobe hit")] {
        let mut function = scene(id, Vec::new(), 0);
        function.name = name.into();
        ok(&mut e, 0, Command::SetFunction { function });
    }
    save(&mut e, slider(SliderMode::Channel, "Fader"));
    e
}

fn save(e: &mut Engine, w: Widget) {
    ok(
        e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole { widgets: vec![w] },
        },
    );
}

fn current(e: &Engine) -> Widget {
    e.show().virtual_console.widgets[0].clone()
}

/// Changes the slider as a client does, from what it is now; its new label.
fn change(e: &mut Engine, f: impl FnOnce(&mut Widget)) -> String {
    let mut w = current(e);
    f(&mut w);
    save(e, w);
    current(e).props.label
}

fn bind(e: &mut Engine, binding: Option<ChannelBinding>) -> String {
    change(e, |w| w.props.channel = binding)
}

fn of(fixture: FixtureId, channel: u16) -> Option<ChannelBinding> {
    Some(ChannelBinding::FixtureChannel { fixture, channel })
}

fn group_channel(group: GroupId, attribute: Attribute) -> Option<ChannelBinding> {
    Some(ChannelBinding::GroupChannel {
        group,
        attribute,
        index: 0,
    })
}

fn raw(address: u16) -> Option<ChannelBinding> {
    Some(ChannelBinding::Raw {
        universe: U1,
        address,
    })
}

fn set_mode(w: &mut Widget, mode: SliderMode) {
    w.kind = WidgetKind::Slider { mode };
}

#[test]
fn a_fader_is_named_after_the_channel_it_is_bound_to() {
    let mut e = with_slider();
    assert_eq!(bind(&mut e, of(SPOT1, 0)), "Spot 1 · Pan");
    // And again when it is bound to something else.
    assert_eq!(bind(&mut e, of(SPOT1, 2)), "Spot 1 · Tilt");
    assert_eq!(
        bind(&mut e, group_channel(G_SPOTS, Attribute::Shutter)),
        "Spots · Shutter"
    );
    assert_eq!(bind(&mut e, raw(300)), "DMX 1.300");
    // The fine byte of a pair, on its own.
    assert_eq!(bind(&mut e, of(SPOT1, 1)), "Spot 1 · Pan (fine)");
}

#[test]
fn channels_with_the_same_name_carry_their_place() {
    let mut show = test_show();
    for d in &mut show.definitions {
        for c in &mut d.channels {
            if c.name == "Gobo Wheel" {
                c.name = "Color Wheel".into();
            }
        }
    }
    let mut e = engine(show);
    save(&mut e, slider(SliderMode::Channel, "Fader"));
    assert_eq!(bind(&mut e, of(SPOT1, 5)), "Spot 1 · Color Wheel (6)");
}

#[test]
fn a_fader_that_moves_nothing_is_a_fader_again() {
    let mut e = with_slider();
    bind(&mut e, of(SPOT1, 0));
    assert_eq!(bind(&mut e, None), "Fader");
}

#[test]
fn a_label_the_operator_chose_stays() {
    let mut e = with_slider();
    bind(&mut e, of(SPOT1, 0));
    change(&mut e, |w| w.props.label = "Drummer".into());
    assert_eq!(bind(&mut e, of(SPOT1, 2)), "Drummer");
    assert_eq!(bind(&mut e, None), "Drummer");
}

#[test]
fn a_label_changed_by_the_same_edit_is_kept() {
    let mut e = with_slider();
    let label = change(&mut e, |w| {
        w.props.channel = of(SPOT1, 0);
        w.props.label = "Fader 9".into();
    });
    assert_eq!(label, "Fader 9");
}

#[test]
fn empty_and_numbered_labels_are_replaced() {
    for label in ["", "Fader", "Fader 12"] {
        let mut e = with_slider();
        change(&mut e, |w| w.props.label = label.into());
        assert_eq!(bind(&mut e, of(SPOT1, 0)), "Spot 1 · Pan", "{label:?}");
    }
    for label in ["Fader left", "Fader 1a", "Faders"] {
        let mut e = with_slider();
        change(&mut e, |w| w.props.label = label.into());
        assert_eq!(bind(&mut e, of(SPOT1, 0)), label);
    }
}

#[test]
fn an_edit_that_does_not_change_what_it_moves_renames_nothing() {
    // A show saved with a bound fader still called "Fader".
    let mut show = test_show();
    let mut w = slider(SliderMode::Channel, "Fader");
    w.props.channel = of(SPOT1, 0);
    show.virtual_console.widgets = vec![w];
    let mut e = engine(show);
    let label = change(&mut e, |w| w.props.x = 40);
    assert_eq!(label, "Fader");
}

#[test]
fn a_new_slider_that_already_moves_something_is_named() {
    let mut e = engine(test_show());
    let mut w = slider(SliderMode::Channel, "Fader");
    w.props.channel = of(SPOT1, 0);
    save(&mut e, w);
    assert_eq!(current(&e).props.label, "Spot 1 · Pan");
}

#[test]
fn playback_and_submaster_faders_take_the_name_of_their_function() {
    for mode in [SliderMode::Playback, SliderMode::Submaster] {
        let mut e = with_slider();
        change(&mut e, |w| set_mode(w, mode));
        let function =
            |e: &mut Engine, f: Option<u32>| change(e, |w| w.function = f.map(FunctionId));
        assert_eq!(function(&mut e, Some(1)), "Warm wash");
        assert_eq!(function(&mut e, Some(2)), "Strobe hit");
        assert_eq!(function(&mut e, None), "Fader");
    }
}

#[test]
fn the_mode_says_which_of_the_two_it_moves() {
    let mut e = with_slider();
    change(&mut e, |w| {
        set_mode(w, SliderMode::Playback);
        w.function = Some(FunctionId(1));
    });
    // The function is kept, but the fader now moves a channel.
    change(&mut e, |w| set_mode(w, SliderMode::Channel));
    assert_eq!(current(&e).props.label, "Fader");
    assert_eq!(bind(&mut e, of(SPOT1, 0)), "Spot 1 · Pan");
    let back = change(&mut e, |w| set_mode(w, SliderMode::Playback));
    assert_eq!(back, "Warm wash");
    let master = change(&mut e, |w| set_mode(w, SliderMode::GrandMaster));
    assert_eq!(master, "Fader");
}

#[test]
fn the_new_name_is_part_of_the_same_undo_step() {
    let mut e = with_slider();
    let depth = e.snapshot().undo_depth;
    bind(&mut e, of(SPOT1, 0));
    assert_eq!(e.snapshot().undo_depth, depth + 1);
    ok(&mut e, 1, Command::Undo);
    assert_eq!(current(&e).props.label, "Fader");
    assert_eq!(current(&e).props.channel, None);
}

#[test]
fn a_fader_of_a_bank_follows_its_new_binding() {
    for (binding, count) in [
        (
            FaderBankBinding::Fixture {
                fixture: SPOT1,
                first_channel: 0,
            },
            1,
        ),
        (
            FaderBankBinding::Group {
                group: G_SPOTS,
                attribute: Attribute::Pan,
                index: 0,
            },
            1,
        ),
        (
            FaderBankBinding::Group {
                group: G_PIXELS,
                attribute: Attribute::Red,
                index: 0,
            },
            2,
        ),
        (FaderBankBinding::None, 1),
    ] {
        let mut e = engine(test_show());
        ok(
            &mut e,
            0,
            Command::AddFaderBank {
                parent: None,
                page: 0,
                x: 0,
                y: 0,
                pages: 1,
                count,
                width: 70,
                height: 220,
                mode: SliderMode::Channel,
                binding: binding.clone(),
            },
        );
        // The names the bank gave ("Pan", "Spot 1", "Bar · 1", "Fader 1").
        let mut console = e.show().virtual_console.clone();
        console.widgets[0].children[0].props.channel = of(SPOT1, 4);
        ok(&mut e, 1, Command::SetVirtualConsole { console });
        assert_eq!(
            e.show().virtual_console.widgets[0].children[0].props.label,
            "Spot 1 · Color Wheel",
            "{binding:?}"
        );
    }
}

#[test]
fn other_widgets_keep_their_labels() {
    let mut e = with_slider();
    let mut button = widget(
        WidgetKind::Button {
            action: ButtonAction::Toggle,
        },
        "Fader",
    );
    button.function = Some(FunctionId(1));
    save(&mut e, button);
    assert_eq!(current(&e).props.label, "Fader");
    let mut knob = widget(WidgetKind::Knob, "");
    knob.function = Some(FunctionId(1));
    save(&mut e, knob);
    assert_eq!(current(&e).props.label, "");
}
