//! Position pads: an XY pad bound to a group (and to no area) sets the pan and
//! tilt of its members directly, on the raw channel layer of the channel
//! faders: taken when moved, released like them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::vc::{ButtonAction, VirtualConsole, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const PAD: WidgetId = WidgetId(1);
const RELEASE_ALL: WidgetId = WidgetId(2);

fn pad(group: Option<GroupId>) -> Widget {
    Widget {
        id: PAD,
        kind: WidgetKind::XyPad,
        props: WidgetProps {
            group,
            ..WidgetProps::default()
        },
        function: None,
        children: Vec::new(),
    }
}

fn release_all() -> Widget {
    Widget {
        id: RELEASE_ALL,
        kind: WidgetKind::Button {
            action: ButtonAction::ReleaseAll,
        },
        props: WidgetProps::default(),
        function: None,
        children: Vec::new(),
    }
}

fn engine_with(group: Option<GroupId>) -> Engine {
    let mut e = engine(test_show());
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![pad(group), release_all()],
            },
        },
    );
    e.tick(0);
    e
}

fn word(e: &Engine, address: usize) -> u16 {
    u16::from(dmx(e, address)) << 8 | u16::from(dmx(e, address + 1))
}

fn at(e: &mut Engine, now: u64, x: f32, y: f32) {
    ok(e, now, Command::WidgetSetPosition { id: PAD, x, y });
    e.tick(now);
}

fn taken(e: &Engine) -> bool {
    e.snapshot()
        .state
        .faders
        .iter()
        .any(|f| f.widget == PAD && f.taken)
}

/// Pan and tilt of spot 1 (addresses 40 and 42) and spot 2 (60 and 62).
fn heads(e: &Engine) -> [u16; 4] {
    [word(e, 40), word(e, 42), word(e, 60), word(e, 62)]
}

#[test]
fn a_position_pad_takes_nothing_until_it_is_moved() {
    let e = engine_with(Some(G_SPOTS));
    assert!(!taken(&e));
    assert_eq!(heads(&e), [0; 4]);
}

#[test]
fn moving_the_pad_sets_pan_and_tilt_of_every_member() {
    let mut e = engine_with(Some(G_SPOTS));
    at(&mut e, 10, 1.0, 0.0);
    assert!(taken(&e));
    assert_eq!(heads(&e), [65535, 0, 65535, 0]);
    at(&mut e, 20, 0.0, 1.0);
    assert_eq!(heads(&e), [0, 65535, 0, 65535]);
    at(&mut e, 30, 0.5, 0.25);
    for (got, want) in heads(&e).into_iter().zip([32768, 16384, 32768, 16384]) {
        assert!(got.abs_diff(want) <= 1, "{got} vs {want}");
    }
}

#[test]
fn releasing_gives_pan_and_tilt_back_to_the_layers_below() {
    let mut e = engine_with(Some(G_SPOTS));
    at(&mut e, 10, 1.0, 1.0);
    ok(&mut e, 20, Command::WidgetPress { id: RELEASE_ALL });
    e.tick(20);
    assert!(!taken(&e));
    assert_eq!(heads(&e), [0; 4]);
}

#[test]
fn a_pad_bound_to_nothing_refuses_to_move() {
    let mut e = engine_with(None);
    err(
        &mut e,
        10,
        Command::WidgetSetPosition {
            id: PAD,
            x: 0.5,
            y: 0.5,
        },
    );
    assert!(!taken(&e));
}

#[test]
fn a_group_without_pan_and_tilt_leaves_the_pad_driving_nothing() {
    let mut e = engine_with(Some(G_DIMMERS));
    assert!(e
        .compiled()
        .warnings
        .iter()
        .any(|w| w.contains("console fader 1")));
    err(
        &mut e,
        10,
        Command::WidgetSetPosition {
            id: PAD,
            x: 0.5,
            y: 0.5,
        },
    );
}

#[test]
fn removing_the_group_unbinds_the_pad_and_frees_its_channels() {
    let mut e = engine_with(Some(G_SPOTS));
    at(&mut e, 10, 1.0, 1.0);
    ok(&mut e, 20, Command::RemoveGroup { id: G_SPOTS });
    e.tick(20);
    assert!(!taken(&e));
    assert_eq!(heads(&e), [0; 4]);
}
