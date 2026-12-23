//! Palette buttons and the live palettes layer (SPEC §7.6, §8.2).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::function::{Direction, RunMode};
use klight_model::palette::{Palette, PaletteKind};
use klight_model::vc::{
    widget_light, ButtonAction, VirtualConsole, Widget, WidgetKind, WidgetLight, WidgetProps,
};
use klight_model::*;

const MS: u64 = 1000;
const RED: PaletteId = PaletteId(1);
const BLUE: PaletteId = PaletteId(2);
const HALF: PaletteId = PaletteId(3);
const LEFT: PaletteId = PaletteId(4);
const B_RED: WidgetId = WidgetId(1);
const B_BLUE: WidgetId = WidgetId(2);
const B_HALF: WidgetId = WidgetId(3);
const B_LEFT: WidgetId = WidgetId(4);
const B_FLASH: WidgetId = WidgetId(5);
const BASE: FunctionId = FunctionId(1);
const FX: FunctionId = FunctionId(2);
const DIMS: FunctionId = FunctionId(3);

fn palette(id: PaletteId, kind: PaletteKind, value: AttributeValue) -> Palette {
    Palette {
        id,
        name: format!("palette {}", id.0),
        kind,
        generic: vec![value],
        per_fixture: vec![],
    }
}

fn color(r: f32, g: f32, b: f32) -> AttributeValue {
    AttributeValue::Color {
        color: Color { r, g, b },
    }
}

fn palette_button(
    id: WidgetId,
    action: ButtonAction,
    palette: PaletteId,
    group: GroupId,
    fade: TimeValue,
) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Button { action },
        props: WidgetProps {
            palette: Some(palette),
            group: Some(group),
            fade,
            ..WidgetProps::default()
        },
        function: None,
        children: Vec::new(),
    }
}

fn buttons(fade: TimeValue) -> Vec<Widget> {
    vec![
        palette_button(B_RED, ButtonAction::Palette, RED, G_PIXELS, fade),
        palette_button(B_BLUE, ButtonAction::Palette, BLUE, G_PIXELS, fade),
        palette_button(B_HALF, ButtonAction::Palette, HALF, G_DIMMERS, fade),
        palette_button(B_LEFT, ButtonAction::Palette, LEFT, G_SPOTS, fade),
        palette_button(B_FLASH, ButtonAction::PaletteFlash, BLUE, G_PIXELS, fade),
    ]
}

fn set_console(e: &mut Engine, widgets: Vec<Widget>) {
    ok(
        e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole { widgets },
        },
    );
}

/// The bar lit green at full by a scene, the dimmers by a scene at `dims`,
/// four palettes and the buttons, all with `fade`.
fn rig(dims: f32, fade: TimeValue) -> Engine {
    rig_with(test_show(), dims, fade)
}

fn rig_with(show: Show, dims: f32, fade: TimeValue) -> Engine {
    let mut e = engine(show);
    let base = scene(
        BASE.0,
        vec![
            explicit(group(G_PIXELS), intensity(1.0)),
            explicit(group(G_PIXELS), color(0.0, 1.0, 0.0)),
        ],
        0,
    );
    let dimmers = scene(DIMS.0, vec![explicit(group(G_DIMMERS), intensity(dims))], 0);
    for function in [base, dimmers] {
        ok(&mut e, 0, Command::SetFunction { function });
    }
    for p in [
        palette(RED, PaletteKind::Color, color(1.0, 0.0, 0.0)),
        palette(BLUE, PaletteKind::Color, color(0.0, 0.0, 1.0)),
        palette(HALF, PaletteKind::Intensity, intensity(0.5)),
        palette(
            LEFT,
            PaletteKind::Position,
            AttributeValue::Position {
                pan: -270.0,
                tilt: 0.0,
            },
        ),
    ] {
        ok(&mut e, 0, Command::SetPalette { palette: p });
    }
    set_console(&mut e, buttons(fade));
    for id in [BASE, DIMS] {
        ok(&mut e, 0, Command::StartFunction { id });
    }
    e.tick(0);
    e
}

fn press(e: &mut Engine, id: WidgetId, now: u64) {
    ok(e, now, Command::WidgetPress { id });
    ok(e, now, Command::WidgetRelease { id });
}

/// Red, green and blue of the first pixel of the bar.
fn pixel(e: &Engine) -> (u8, u8, u8) {
    (dmx(e, 100), dmx(e, 101), dmx(e, 102))
}

fn light(e: &Engine, id: WidgetId) -> WidgetLight {
    let w = e.show().virtual_console.find(id).unwrap().clone();
    let state = e.snapshot().state;
    widget_light(
        &w,
        false,
        &state.active,
        &state.palettes,
        &Default::default(),
    )
}

fn word(e: &Engine, address: usize) -> u16 {
    u16::from(dmx(e, address)) << 8 | u16::from(dmx(e, address + 1))
}

#[test]
fn a_color_palette_overrides_the_scene_and_its_release_gives_it_back() {
    let mut e = rig(1.0, TimeValue::ZERO);
    assert_eq!(pixel(&e), (0, 255, 0));
    press(&mut e, B_RED, 10 * MS);
    e.tick(10 * MS);
    assert_eq!(pixel(&e), (255, 0, 0));
    assert_eq!(light(&e, B_RED), WidgetLight::On);
    assert_eq!(e.snapshot().state.palettes, vec![B_RED]);
    press(&mut e, B_RED, 20 * MS);
    e.tick(20 * MS);
    assert_eq!(pixel(&e), (0, 255, 0));
    assert_eq!(light(&e, B_RED), WidgetLight::Off);
    assert!(e.snapshot().state.palettes.is_empty());
}

#[test]
fn a_color_palette_overrides_a_running_color_effect() {
    let mut e = rig(1.0, TimeValue::ZERO);
    let fx = FunctionKind::MatrixEffect(MatrixEffect {
        group: G_PIXELS,
        algorithm: MatrixAlgorithm::Chase {
            color: Color {
                r: 0.0,
                g: 1.0,
                b: 1.0,
            },
            background: Color::BLACK,
            width: 1,
            tail: 0,
        },
        step: TimeValue::Ms(1000),
        direction: Direction::Forward,
        axis: MatrixAxis::Horizontal,
        controls: MatrixControls::Color,
        run_mode: RunMode::Loop,
        fade_in: TimeValue::ZERO,
        fade_out: TimeValue::ZERO,
    });
    let function = Function {
        id: FX,
        folder: None,
        name: "fx".into(),
        kind: fx,
    };
    ok(&mut e, 0, Command::SetFunction { function });
    ok(&mut e, 0, Command::StartFunction { id: FX });
    e.tick(10 * MS);
    let with_effect: Vec<u8> = (100..112).map(|a| dmx(&e, a)).collect();
    press(&mut e, B_RED, 10 * MS);
    for t in [10, 500, 1500, 3000] {
        e.tick(t * MS);
        for h in 0..4 {
            let a = 100 + 3 * h;
            assert_eq!((dmx(&e, a), dmx(&e, a + 1), dmx(&e, a + 2)), (255, 0, 0));
        }
    }
    press(&mut e, B_RED, 4010 * MS);
    e.tick(4010 * MS);
    let after: Vec<u8> = (100..112).map(|a| dmx(&e, a)).collect();
    assert_eq!(
        after, with_effect,
        "the effect plays again, one cycle later"
    );
}

#[test]
fn the_last_palette_pressed_wins_and_releasing_it_returns_to_the_other() {
    let mut e = rig(1.0, TimeValue::ZERO);
    press(&mut e, B_RED, 10 * MS);
    press(&mut e, B_BLUE, 20 * MS);
    e.tick(20 * MS);
    assert_eq!(pixel(&e), (0, 0, 255));
    assert_eq!(e.snapshot().state.palettes, vec![B_RED, B_BLUE]);
    // Red pressed again goes back on top.
    press(&mut e, B_RED, 30 * MS);
    press(&mut e, B_RED, 30 * MS);
    e.tick(30 * MS);
    assert_eq!(pixel(&e), (255, 0, 0));
    assert_eq!(e.snapshot().state.palettes, vec![B_BLUE, B_RED]);
    press(&mut e, B_RED, 40 * MS);
    e.tick(40 * MS);
    assert_eq!(pixel(&e), (0, 0, 255));
    press(&mut e, B_BLUE, 50 * MS);
    e.tick(50 * MS);
    assert_eq!(pixel(&e), (0, 255, 0));
}

#[test]
fn intensity_palettes_merge_highest_takes_precedence() {
    let mut e = rig(0.8, TimeValue::ZERO);
    assert_eq!(dmx(&e, 1), 204);
    press(&mut e, B_HALF, 10 * MS);
    e.tick(10 * MS);
    assert_eq!(dmx(&e, 1), 204, "the scene is higher");
    let mut e = rig(0.2, TimeValue::ZERO);
    press(&mut e, B_HALF, 10 * MS);
    e.tick(10 * MS);
    assert_eq!((dmx(&e, 1), dmx(&e, 2)), (128, 128));
    press(&mut e, B_HALF, 20 * MS);
    e.tick(20 * MS);
    assert_eq!(dmx(&e, 1), 51);
}

#[test]
fn a_palette_fades_in_and_out_monotonically_with_the_button_fade() {
    let mut e = rig(0.0, TimeValue::Ms(1000));
    press(&mut e, B_RED, 0);
    press(&mut e, B_HALF, 0);
    let mut last = (0u8, 255u8, 0u8);
    for step in 0..=110u64 {
        e.tick(step * 10 * MS);
        let (r, g, _) = pixel(&e);
        assert!(r >= last.0 && g <= last.1, "fade in at step {step}");
        assert!(dmx(&e, 1) >= last.2, "intensity at step {step}");
        last = (r, g, dmx(&e, 1));
        if step == 50 {
            // Half way: the color crossfades from the scene's green.
            assert!(
                (120..=135).contains(&r) && (120..=135).contains(&g),
                "{r} {g}"
            );
            assert!((60..=68).contains(&dmx(&e, 1)));
        }
    }
    assert_eq!((pixel(&e), dmx(&e, 1)), ((255, 0, 0), 128));
    press(&mut e, B_RED, 2000 * MS);
    press(&mut e, B_HALF, 2000 * MS);
    assert_eq!(
        light(&e, B_RED),
        WidgetLight::Off,
        "not lit while fading out"
    );
    for step in 0..=110u64 {
        e.tick((2000 + step * 10) * MS);
        let (r, g, _) = pixel(&e);
        assert!(r <= last.0 && g >= last.1, "fade out at step {step}");
        assert!(dmx(&e, 1) <= last.2, "intensity at step {step}");
        last = (r, g, dmx(&e, 1));
    }
    assert_eq!((pixel(&e), dmx(&e, 1)), ((0, 255, 0), 0));
}

#[test]
fn pressing_again_while_fading_out_fades_back_in_from_there() {
    let mut e = rig(0.0, TimeValue::Ms(1000));
    press(&mut e, B_HALF, 0);
    e.tick(1000 * MS);
    press(&mut e, B_HALF, 1000 * MS);
    e.tick(1500 * MS);
    let half_way = dmx(&e, 1);
    assert!((60..=68).contains(&half_way), "{half_way}");
    press(&mut e, B_HALF, 1500 * MS);
    e.tick(1500 * MS);
    assert_eq!(dmx(&e, 1), half_way, "no jump");
    e.tick(1600 * MS);
    assert!(dmx(&e, 1) > half_way);
}

#[test]
fn the_programmer_and_the_raw_channels_stay_above_the_palettes() {
    let mut e = rig(1.0, TimeValue::ZERO);
    press(&mut e, B_RED, 10 * MS);
    ok(
        &mut e,
        10 * MS,
        Command::ProgrammerSet {
            target: group(G_PIXELS),
            value: color(0.0, 0.0, 1.0),
        },
    );
    e.tick(10 * MS);
    assert_eq!(pixel(&e), (0, 0, 255));
    ok(&mut e, 20 * MS, Command::ProgrammerClear);
    ok(
        &mut e,
        20 * MS,
        Command::SetChannel {
            universe: U1,
            address: 101,
            value: Some(77),
        },
    );
    e.tick(20 * MS);
    assert_eq!(pixel(&e), (255, 77, 0));
}

#[test]
fn a_position_palette_respects_the_position_limits() {
    let mut show = test_show();
    for f in &mut show.fixtures {
        if f.id == SPOT1 {
            f.position_limits = Some(PositionLimits {
                pan_min: -90.0,
                pan_max: 60.0,
                tilt_min: -20.0,
                tilt_max: 30.0,
            });
        }
    }
    let mut e = rig_with(show, 1.0, TimeValue::Ms(500));
    let (min, _) = klight_fixtures::convert::limits_to_dmx(
        Orientation::default(),
        &e.show().fixtures[4].position_limits.unwrap(),
        540.0,
        270.0,
    )
    .0;
    press(&mut e, B_LEFT, 0);
    for step in 0..=60u64 {
        e.tick(step * 10 * MS);
        assert!(word(&e, 40) >= min.saturating_sub(1), "step {step}");
    }
    assert!(word(&e, 40).abs_diff(min) <= 1);
}

#[test]
fn a_flash_palette_is_applied_while_held() {
    let mut e = rig(1.0, TimeValue::ZERO);
    ok(&mut e, 10 * MS, Command::WidgetPress { id: B_FLASH });
    e.tick(10 * MS);
    assert_eq!(pixel(&e), (0, 0, 255));
    assert_eq!(light(&e, B_FLASH), WidgetLight::On);
    ok(&mut e, 20 * MS, Command::WidgetRelease { id: B_FLASH });
    e.tick(20 * MS);
    assert_eq!(pixel(&e), (0, 255, 0));
    assert_eq!(light(&e, B_FLASH), WidgetLight::Off);
}

#[test]
fn a_button_without_palette_or_group_or_with_a_missing_one_is_an_error() {
    let mut e = rig(1.0, TimeValue::ZERO);
    let mut no_palette =
        palette_button(B_RED, ButtonAction::Palette, RED, G_PIXELS, TimeValue::ZERO);
    no_palette.props.palette = None;
    let mut no_group = palette_button(
        B_BLUE,
        ButtonAction::Palette,
        RED,
        G_PIXELS,
        TimeValue::ZERO,
    );
    no_group.props.group = None;
    let missing = palette_button(
        B_HALF,
        ButtonAction::Palette,
        PaletteId(99),
        G_PIXELS,
        TimeValue::ZERO,
    );
    set_console(&mut e, vec![no_palette, no_group, missing]);
    for id in [B_RED, B_BLUE, B_HALF] {
        err(&mut e, 10 * MS, Command::WidgetPress { id });
    }
    assert!(e.snapshot().state.palettes.is_empty());
}

#[test]
fn stop_all_removes_the_palettes_with_their_fade() {
    let mut e = rig(1.0, TimeValue::Ms(1000));
    press(&mut e, B_RED, 0);
    e.tick(1000 * MS);
    let mut widgets = buttons(TimeValue::Ms(1000));
    widgets.push(Widget {
        id: WidgetId(9),
        kind: WidgetKind::Button {
            action: ButtonAction::StopAll,
        },
        props: WidgetProps::default(),
        function: None,
        children: Vec::new(),
    });
    set_console(&mut e, widgets);
    assert_eq!(
        e.snapshot().state.palettes,
        vec![B_RED],
        "unchanged button stays"
    );
    press(&mut e, WidgetId(9), 1000 * MS);
    assert!(e.snapshot().state.palettes.is_empty());
    e.tick(1500 * MS);
    assert!(dmx(&e, 100) > 0, "fading out");
    e.tick(2000 * MS);
    assert_eq!(dmx(&e, 100), 0);
}

#[test]
fn in_a_solo_frame_a_palette_button_removes_its_siblings() {
    let mut e = rig(1.0, TimeValue::ZERO);
    let solo = Widget {
        id: WidgetId(10),
        kind: WidgetKind::SoloFrame {
            pages: 1,
            circular: false,
            page_names: Vec::new(),
        },
        props: WidgetProps::default(),
        function: None,
        children: vec![
            palette_button(B_RED, ButtonAction::Palette, RED, G_PIXELS, TimeValue::ZERO),
            palette_button(
                B_BLUE,
                ButtonAction::Palette,
                BLUE,
                G_PIXELS,
                TimeValue::ZERO,
            ),
            Widget {
                id: WidgetId(11),
                kind: WidgetKind::Button {
                    action: ButtonAction::Toggle,
                },
                props: WidgetProps::default(),
                function: Some(DIMS),
                children: Vec::new(),
            },
        ],
    };
    set_console(&mut e, vec![solo]);
    press(&mut e, B_RED, 10 * MS);
    press(&mut e, B_BLUE, 20 * MS);
    assert_eq!(e.snapshot().state.palettes, vec![B_BLUE]);
    assert!(
        !e.snapshot().state.active.iter().any(|a| a.id == DIMS),
        "the palette stopped the sibling function"
    );
    press(&mut e, WidgetId(11), 30 * MS);
    assert!(e.snapshot().state.palettes.is_empty());
}

#[test]
fn a_restart_applies_the_palettes_again() {
    let mut e = rig(1.0, TimeValue::Ms(1000));
    press(&mut e, B_RED, 0);
    press(&mut e, B_BLUE, 0);
    e.tick(1000 * MS);
    let state = e.runtime_state();
    assert_eq!(state.palettes, vec![B_RED, B_BLUE]);
    let mut fresh = engine(Show::clone(e.show()));
    let warnings = fresh.restore(5000 * MS, &state);
    assert!(warnings.is_empty(), "{warnings:?}");
    fresh.tick(5000 * MS);
    assert_eq!(pixel(&fresh), (0, 0, 255), "at once, without fade");
    assert_eq!(fresh.snapshot().state.palettes, vec![B_RED, B_BLUE]);
}

#[test]
fn editing_an_applied_palette_changes_the_lights_and_changing_the_button_removes_it() {
    let mut e = rig(1.0, TimeValue::ZERO);
    press(&mut e, B_RED, 10 * MS);
    ok(
        &mut e,
        20 * MS,
        Command::SetPalette {
            palette: palette(RED, PaletteKind::Color, color(1.0, 1.0, 0.0)),
        },
    );
    e.tick(20 * MS);
    assert_eq!(pixel(&e), (255, 255, 0));
    let mut widgets = buttons(TimeValue::ZERO);
    widgets[0].props.group = Some(G_DIMMERS);
    set_console(&mut e, widgets);
    e.tick(30 * MS);
    assert!(e.snapshot().state.palettes.is_empty());
    assert_eq!(pixel(&e), (0, 255, 0));
}

/// The pan of a spot from `from`, set by nothing, to the left palette
/// (pan 0) must be a straight line, whatever the tick rate.
fn assert_straight(e: &Engine, from: u16, step: u64, steps: u64) {
    let want = u64::from(from) * (steps - step) / steps;
    let got = word(e, 40);
    assert!(
        u64::from(got).abs_diff(want) <= 64,
        "step {step}: {got} is not {want}"
    );
}

#[test]
fn a_position_palette_fades_evenly_from_where_the_lights_stayed() {
    let mut e = rig(1.0, TimeValue::Ms(1000));
    raw_pan(&mut e, 0, Some(200));
    raw_pan(&mut e, 10, None);
    let from = word(&e, 40);
    assert_eq!(from >> 8, 200);
    press(&mut e, B_LEFT, 1000 * MS);
    for step in 0..=100u64 {
        e.tick((1000 + step * 10) * MS);
        assert_straight(&e, from, step, 100);
    }
    assert_eq!(word(&e, 40), 0);
}

#[test]
fn a_position_palette_removed_half_way_leaves_the_lights_there() {
    let mut e = rig(1.0, TimeValue::Ms(1000));
    raw_pan(&mut e, 0, Some(200));
    raw_pan(&mut e, 10, None);
    let from = word(&e, 40);
    press(&mut e, B_LEFT, 1000 * MS);
    for step in 0..=50u64 {
        e.tick((1000 + step * 10) * MS);
    }
    assert_straight(&e, from, 50, 100);
    let half = word(&e, 40);
    press(&mut e, B_LEFT, 1500 * MS);
    for step in 0..=120u64 {
        e.tick((1500 + step * 10) * MS);
        assert_eq!(word(&e, 40), half, "step {step}");
    }
}

fn raw_pan(e: &mut Engine, ms: u64, value: Option<u8>) {
    ok(
        e,
        ms * MS,
        Command::SetChannel {
            universe: U1,
            address: 40,
            value,
        },
    );
    e.tick(ms * MS);
}

#[test]
fn in_a_solo_frame_the_next_position_palette_fades_from_where_the_lights_are() {
    let mut e = rig(1.0, TimeValue::Ms(1000));
    let right = PaletteId(5);
    let position = AttributeValue::Position {
        pan: 0.0,
        tilt: 0.0,
    };
    let palette = palette(right, PaletteKind::Position, position);
    ok(&mut e, 0, Command::SetPalette { palette });
    let button = |id, palette| {
        palette_button(
            id,
            ButtonAction::Palette,
            palette,
            G_SPOTS,
            TimeValue::Ms(1000),
        )
    };
    let solo = Widget {
        id: WidgetId(10),
        kind: WidgetKind::SoloFrame {
            pages: 1,
            circular: false,
            page_names: Vec::new(),
        },
        props: WidgetProps::default(),
        function: None,
        children: vec![button(B_LEFT, LEFT), button(B_RED, right)],
    };
    set_console(&mut e, vec![solo]);
    press(&mut e, B_RED, 0);
    e.tick(0);
    e.tick(1000 * MS);
    let from = word(&e, 40);
    assert!(from.abs_diff(32768) <= 1);
    press(&mut e, B_LEFT, 2000 * MS);
    for step in 0..=100u64 {
        e.tick((2000 + step * 10) * MS);
        assert_straight(&e, from, step, 100);
    }
}
