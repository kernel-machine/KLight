//! A mapping lives as long as its widget: deleting the widget removes it, and
//! a new widget under an old id starts with none.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::input_map::{InputMapping, InputMessage, InputTarget};
use klight_model::vc::{
    FaderBankBinding, SliderMode, VirtualConsole, Widget, WidgetKind, WidgetProps,
};
use klight_model::*;

fn widget(id: u32, kind: WidgetKind, children: Vec<Widget>) -> Widget {
    Widget {
        id: WidgetId(id),
        kind,
        props: WidgetProps::default(),
        function: None,
        children,
    }
}

fn fader(id: u32) -> Widget {
    widget(
        id,
        WidgetKind::Slider {
            mode: SliderMode::Channel,
        },
        Vec::new(),
    )
}

fn frame(id: u32, children: Vec<Widget>) -> Widget {
    let kind = WidgetKind::Frame {
        pages: 2,
        circular: false,
        page_names: Vec::new(),
    };
    widget(id, kind, children)
}

fn mappings(targets: &[InputTarget]) -> Vec<InputMapping> {
    targets
        .iter()
        .zip(0..)
        .map(|(target, n)| InputMapping {
            id: MappingId(u32::from(n) + 1),
            device: "pad".into(),
            message: InputMessage::MidiCc {
                channel: 0,
                controller: n,
            },
            target: target.clone(),
        })
        .collect()
}

fn on(id: u32) -> InputTarget {
    InputTarget::Widget { id: WidgetId(id) }
}

fn release(id: u32) -> InputTarget {
    InputTarget::FaderRelease {
        fader: WidgetId(id),
    }
}

fn targets(e: &Engine) -> Vec<InputTarget> {
    e.show()
        .input_mappings
        .iter()
        .map(|m| m.target.clone())
        .collect()
}

fn set(e: &mut Engine, widgets: Vec<Widget>) {
    let console = VirtualConsole { widgets };
    ok(e, 1, Command::SetVirtualConsole { console });
}

/// A fader on its own and a frame holding another, everything mapped.
fn mapped() -> (Engine, Vec<InputTarget>) {
    let mut e = engine(test_show());
    set(&mut e, vec![fader(1), frame(2, vec![fader(3)])]);
    let all = vec![
        on(1),
        release(1),
        InputTarget::GrandMaster,
        InputTarget::Blackout,
        InputTarget::TapTempo,
        InputTarget::FramePageNext { frame: WidgetId(2) },
        InputTarget::FramePagePrevious { frame: WidgetId(2) },
        on(3),
        release(3),
    ];
    ok(
        &mut e,
        1,
        Command::SetInputMappings {
            mappings: mappings(&all),
        },
    );
    (e, all)
}

#[test]
fn deleting_a_widget_removes_the_mappings_that_drive_it() {
    let (mut e, all) = mapped();
    // The frame goes, with what is in it.
    set(&mut e, vec![fader(1)]);
    assert_eq!(targets(&e), all[..5]);
    set(&mut e, Vec::new());
    assert_eq!(targets(&e), all[2..5], "the global ones stay");
}

#[test]
fn undo_brings_back_the_widget_with_its_mappings() {
    let (mut e, all) = mapped();
    set(&mut e, Vec::new());
    ok(&mut e, 2, Command::Undo);
    assert_eq!(targets(&e), all);
    assert_eq!(e.show().virtual_console.widgets.len(), 2);
}

#[test]
fn changing_or_moving_a_widget_keeps_its_mappings() {
    let (mut e, all) = mapped();
    let mut moved = fader(1);
    moved.props.label = "Front".into();
    set(&mut e, vec![frame(2, vec![fader(3), moved])]);
    assert_eq!(targets(&e), all);
}

/// Regression: a show saved with mappings of widgets deleted back then gave
/// them to whatever was created next under the same ids.
#[test]
fn a_new_widget_does_not_inherit_the_mappings_of_a_deleted_one() {
    let mut show = test_show();
    show.input_mappings = mappings(&[on(1), InputTarget::Blackout]);
    let mut e = engine(show);
    set(&mut e, vec![fader(1)]);
    assert_eq!(targets(&e), vec![InputTarget::Blackout]);
}

#[test]
fn the_faders_of_a_new_bank_start_without_mappings() {
    let mut show = test_show();
    show.input_mappings = mappings(&[on(2), release(3), InputTarget::GrandMaster]);
    let mut e = engine(show);
    ok(
        &mut e,
        1,
        Command::AddFaderBank {
            parent: None,
            page: 0,
            x: 0,
            y: 0,
            pages: 1,
            count: 4,
            width: 70,
            height: 220,
            mode: SliderMode::Channel,
            binding: FaderBankBinding::None,
        },
    );
    assert_eq!(targets(&e), vec![InputTarget::GrandMaster]);
}

fn key_mapping(code: &str, ctrl: bool) -> InputMapping {
    InputMapping {
        id: MappingId(1),
        device: "keyboard".into(),
        message: InputMessage::Key {
            code: code.into(),
            ctrl,
            shift: false,
            alt: false,
        },
        target: on(1),
    }
}

#[test]
fn a_key_the_browser_keeps_cannot_be_mapped() {
    let mut e = engine(test_show());
    set(&mut e, vec![fader(1)]);
    err(
        &mut e,
        2,
        Command::SetInputMappings {
            mappings: vec![key_mapping("KeyW", true)],
        },
    );
    assert!(e.show().input_mappings.is_empty());
    ok(
        &mut e,
        3,
        Command::SetInputMappings {
            mappings: vec![key_mapping("KeyW", false)],
        },
    );
    assert_eq!(e.show().input_mappings.len(), 1);
}

/// A file with a key the browser keeps (Tab) must not block every later edit
/// of the mappings: the key is dropped on loading, with a warning.
#[test]
fn a_loaded_show_loses_the_keys_that_cannot_be_mapped() {
    let mut show = test_show();
    show.input_mappings = vec![key_mapping("Tab", false), key_mapping("KeyG", false)];
    let mut e = engine(Show::new("empty"));
    let out = ok(
        &mut e,
        1,
        Command::LoadShow {
            show: Box::new(show),
        },
    );
    assert!(
        out.warnings.iter().any(|w| w.contains("Tab")),
        "{:?}",
        out.warnings
    );
    assert_eq!(e.show().input_mappings, vec![key_mapping("KeyG", false)]);
    // The list can be edited again, the good key kept.
    ok(
        &mut e,
        2,
        Command::SetInputMappings {
            mappings: vec![key_mapping("KeyG", false)],
        },
    );
}

/// The show the engine starts with (read from disk at boot, not through
/// `LoadShow`) must not keep a key the browser keeps either: otherwise every
/// later edit of the mappings is refused.
#[test]
fn the_show_the_engine_starts_with_loses_the_keys_that_cannot_be_mapped() {
    let mut show = test_show();
    show.input_mappings = vec![key_mapping("Tab", false), key_mapping("KeyG", false)];
    let mut e = engine(show);
    assert_eq!(e.show().input_mappings, vec![key_mapping("KeyG", false)]);
    ok(
        &mut e,
        1,
        Command::SetInputMappings {
            mappings: vec![key_mapping("KeyG", false)],
        },
    );
}
