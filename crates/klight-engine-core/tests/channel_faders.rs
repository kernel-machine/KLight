//! Channel faders: sliders that set DMX channels directly, on the raw layer
//! of the Simple Desk, taken when moved and released alone, by bank or all.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::function::{Direction, MovementShape, RunMode};
use klight_model::runtime::{ChannelFader, ChannelOverride};
use klight_model::vc::{
    ButtonAction, ChannelBinding, SliderMode, VirtualConsole, Widget, WidgetKind, WidgetProps,
};
use klight_model::*;

const MS: u64 = 1000;

const BANK: WidgetId = WidgetId(1);
/// Dimmer 1 (address 1), in the bank.
const F_DIM: WidgetId = WidgetId(2);
/// Pan of spot 1 (addresses 40 and 41), in the bank.
const F_PAN: WidgetId = WidgetId(3);
/// The dimmers of the group (addresses 1 and 2), outside the bank.
const F_GROUP: WidgetId = WidgetId(4);
/// DMX address 300, outside the bank.
const F_RAW: WidgetId = WidgetId(5);
const RELEASE_BANK: WidgetId = WidgetId(6);
const RELEASE_ALL: WidgetId = WidgetId(7);

fn fader(id: WidgetId, channel: ChannelBinding, release_ms: u32) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Slider {
            mode: SliderMode::Channel,
        },
        props: WidgetProps {
            channel: Some(channel),
            release_fade: TimeValue::Ms(release_ms),
            ..WidgetProps::default()
        },
        function: None,
        children: Vec::new(),
    }
}

fn button(id: WidgetId, action: ButtonAction) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Button { action },
        props: WidgetProps::default(),
        function: None,
        children: Vec::new(),
    }
}

fn frame(id: WidgetId, pages: u16, children: Vec<Widget>) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Frame {
            pages,
            circular: false,
            page_names: Vec::new(),
        },
        props: WidgetProps::default(),
        function: None,
        children,
    }
}

fn of(fixture: FixtureId, channel: u16) -> ChannelBinding {
    ChannelBinding::FixtureChannel { fixture, channel }
}

fn dimmers() -> ChannelBinding {
    ChannelBinding::GroupChannel {
        group: G_DIMMERS,
        attribute: Attribute::Dimmer,
        index: 0,
    }
}

fn raw(address: u16) -> ChannelBinding {
    ChannelBinding::Raw {
        universe: U1,
        address,
    }
}

fn console_with(release_ms: u32) -> VirtualConsole {
    VirtualConsole {
        widgets: vec![
            frame(
                BANK,
                1,
                vec![
                    fader(F_DIM, of(DIM1, 0), release_ms),
                    fader(F_PAN, of(SPOT1, 0), release_ms),
                    button(RELEASE_BANK, ButtonAction::ReleaseBank),
                ],
            ),
            fader(F_GROUP, dimmers(), release_ms),
            fader(F_RAW, raw(300), release_ms),
            button(RELEASE_ALL, ButtonAction::ReleaseAll),
        ],
    }
}

fn engine_with(console: VirtualConsole) -> Engine {
    let mut e = engine(test_show());
    ok(&mut e, 0, Command::SetVirtualConsole { console });
    e.tick(0);
    e
}

fn console_engine() -> Engine {
    engine_with(console_with(0))
}

fn set(e: &mut Engine, now: u64, id: WidgetId, value: f32) {
    ok(e, now, Command::WidgetSetValue { id, value });
    e.tick(now);
}

fn release(e: &mut Engine, now: u64, widget: WidgetId) {
    ok(e, now, Command::ReleaseWidgetChannels { widget });
    e.tick(now);
}

fn state(e: &Engine, id: WidgetId) -> ChannelFader {
    *e.snapshot()
        .state
        .faders
        .iter()
        .find(|f| f.widget == id)
        .expect("a channel fader")
}

fn taken(e: &Engine) -> Vec<WidgetId> {
    e.snapshot()
        .state
        .faders
        .iter()
        .filter(|f| f.taken)
        .map(|f| f.widget)
        .collect()
}

fn held(e: &Engine) -> Vec<ChannelOverride> {
    e.snapshot().state.channels
}

/// The value the core publishes for a fader that is not taken.
fn below(e: &Engine, id: WidgetId) -> f32 {
    e.shared()
        .fader_levels()
        .into_iter()
        .find(|(w, _)| *w == id)
        .expect("a level")
        .1
}

fn word(e: &Engine, address: usize) -> u16 {
    u16::from(dmx(e, address)) << 8 | u16::from(dmx(e, address + 1))
}

fn play(e: &mut Engine, now: u64, function: Function) {
    let id = function.id;
    ok(e, now, Command::SetFunction { function });
    ok(e, now, Command::StartFunction { id });
}

/// A scene holding dimmer 1 at `level` and spot 1 at pan 0.
fn scene_below(e: &mut Engine, level: f32) {
    let f = scene(
        1,
        vec![
            explicit(fixture(DIM1), intensity(level)),
            explicit(
                fixture(SPOT1),
                AttributeValue::Position {
                    pan: 0.0,
                    tilt: 0.0,
                },
            ),
        ],
        0,
    );
    play(e, 1, f);
    e.tick(1);
}

#[test]
fn a_fader_takes_nothing_until_it_is_moved() {
    let mut e = console_engine();
    scene_below(&mut e, 0.4);
    assert_eq!(dmx(&e, 1), 102);
    assert!(held(&e).is_empty());
    assert!(taken(&e).is_empty());
    assert_eq!(e.snapshot().state.faders.len(), 4);
    // Loading the show again takes nothing either.
    let show = Box::new(e.show().as_ref().clone());
    ok(&mut e, 2, Command::LoadShow { show });
    e.tick(2);
    assert!(held(&e).is_empty());
}

#[test]
fn a_taken_fader_overrides_scenes_effects_programmer_and_preview() {
    let mut e = console_engine();
    scene_below(&mut e, 1.0);
    let movement = Function {
        id: FunctionId(2),
        folder: None,
        name: "efx".into(),
        kind: FunctionKind::MovementEffect(MovementEffect {
            group: G_SPOTS,
            shape: MovementShape::Circle,
            center_pan: 0.0,
            center_tilt: 0.0,
            width: 200.0,
            height: 100.0,
            period: TimeValue::Ms(1000),
            phase_spread: 0.0,
            direction: Direction::Forward,
            rotation: 0.0,
            mirror: MovementMirror::None,
            run_mode: RunMode::Loop,
            relative: false,
            area: None,
            fade_in: TimeValue::ZERO,
            fade_out: TimeValue::ZERO,
        }),
    };
    play(&mut e, 2, movement);
    ok(
        &mut e,
        3,
        Command::ProgrammerSet {
            target: fixture(DIM1),
            value: intensity(0.8),
        },
    );
    ok(
        &mut e,
        4,
        Command::SetPreview {
            values: vec![explicit(fixture(DIM1), intensity(0.6))],
            members: vec![fixture(DIM1)],
        },
    );
    set(&mut e, 10, F_DIM, 0.2);
    set(&mut e, 11, F_PAN, 1.0);
    assert_eq!(taken(&e), vec![F_DIM, F_PAN]);
    for t in [20, 250 * MS, 500 * MS, 750 * MS] {
        e.tick(t);
        assert_eq!(dmx(&e, 1), 51, "at {t}");
        assert_eq!(word(&e, 40), u16::MAX, "at {t}");
    }
    assert_eq!(state(&e, F_DIM).level, 0.2);
    assert_eq!(
        held(&e)
            .iter()
            .map(|c| (c.address, c.value, c.widget, c.releasing))
            .collect::<Vec<_>>(),
        vec![
            (1, 51, Some(F_DIM), false),
            (40, 255, Some(F_PAN), false),
            (41, 255, Some(F_PAN), false),
        ]
    );
}

#[test]
fn release_gives_the_channel_back_to_the_layers_below() {
    let mut e = console_engine();
    scene_below(&mut e, 0.4);
    set(&mut e, 10, F_DIM, 1.0);
    assert_eq!(dmx(&e, 1), 255);
    release(&mut e, 20, F_DIM);
    assert_eq!(dmx(&e, 1), 102);
    assert!(held(&e).is_empty());
    assert!(!state(&e, F_DIM).taken);
    // Releasing again is not an error.
    release(&mut e, 30, F_DIM);
    assert_eq!(dmx(&e, 1), 102);
}

#[test]
fn a_release_fade_moves_to_the_value_below_and_then_frees_the_channel() {
    for (held_at, under) in [(1.0_f32, 0.2_f32), (0.1, 0.9)] {
        let mut e = engine_with(console_with(1000));
        scene_below(&mut e, under);
        let goal = dmx(&e, 1);
        set(&mut e, 10 * MS, F_DIM, held_at);
        let start = dmx(&e, 1);
        ok(
            &mut e,
            100 * MS,
            Command::ReleaseWidgetChannels { widget: F_DIM },
        );
        e.tick(100 * MS);
        assert_eq!(dmx(&e, 1), start, "it starts from the held value");
        assert!(!state(&e, F_DIM).taken, "not taken as soon as it releases");
        assert!(held(&e)[0].releasing);
        let mut last = start;
        for step in 1..100u64 {
            e.tick((100 + step * 10) * MS);
            let v = dmx(&e, 1);
            if start > goal {
                assert!(v <= last && v >= goal, "{last} -> {v} towards {goal}");
            } else {
                assert!(v >= last && v <= goal, "{last} -> {v} towards {goal}");
            }
            last = v;
        }
        e.tick(600 * MS);
        e.tick(1100 * MS);
        assert_eq!(dmx(&e, 1), goal);
        assert!(held(&e).is_empty(), "the channel is free at the end");
    }
}

#[test]
fn a_release_fade_is_halfway_at_half_its_time() {
    let mut e = engine_with(console_with(1000));
    set(&mut e, 0, F_RAW, 1.0);
    ok(&mut e, 0, Command::ReleaseWidgetChannels { widget: F_RAW });
    e.tick(500 * MS);
    assert!((127..=128).contains(&dmx(&e, 300)), "{}", dmx(&e, 300));
}

#[test]
fn a_release_fade_in_beats_follows_the_tempo() {
    let mut console = console_with(0);
    console.widgets[2].props.release_fade = TimeValue::Beats(2.0);
    let mut e = engine_with(console);
    ok(&mut e, 0, Command::SetBpm { bpm: 60.0 });
    set(&mut e, 0, F_RAW, 1.0);
    ok(&mut e, 0, Command::ReleaseWidgetChannels { widget: F_RAW });
    e.tick(1000 * MS);
    assert!((127..=128).contains(&dmx(&e, 300)), "{}", dmx(&e, 300));
    e.tick(2000 * MS);
    assert_eq!(dmx(&e, 300), 0);
    assert!(held(&e).is_empty());
}

#[test]
fn a_16_bit_channel_is_driven_and_released_as_one_value() {
    let mut e = engine_with(console_with(1000));
    scene_below(&mut e, 0.0);
    let goal = word(&e, 40);
    set(&mut e, 10 * MS, F_PAN, 0.25);
    assert_eq!(word(&e, 40), 16384);
    ok(
        &mut e,
        20 * MS,
        Command::ReleaseWidgetChannels { widget: F_PAN },
    );
    let mut last = word(&e, 40);
    for step in 1..=100u64 {
        e.tick((20 + step * 10) * MS);
        let v = word(&e, 40);
        assert!(v >= last && v <= goal, "{last} -> {v} towards {goal}");
        last = v;
    }
    assert_eq!(last, goal);
}

#[test]
fn a_group_fader_writes_the_channel_of_every_member() {
    let mut e = console_engine();
    set(&mut e, 10, F_GROUP, 0.5);
    assert_eq!((dmx(&e, 1), dmx(&e, 2)), (128, 128));
    release(&mut e, 20, F_GROUP);
    assert_eq!((dmx(&e, 1), dmx(&e, 2)), (0, 0));
}

#[test]
fn a_member_without_the_channel_is_left_out_with_a_warning() {
    let mut show = test_show();
    show.groups[0].members.push(GroupMember {
        fixture: RGB,
        head: 0,
        grid: None,
    });
    let mut e = engine(show);
    let outcome = ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: console_with(0),
        },
    );
    assert!(
        outcome.warnings.iter().any(|w| w.contains("RGB")),
        "{:?}",
        outcome.warnings
    );
    set(&mut e, 10, F_GROUP, 1.0);
    assert_eq!((dmx(&e, 1), dmx(&e, 2), dmx(&e, 10)), (255, 255, 0));
}

#[test]
fn a_raw_binding_and_a_fine_channel_drive_one_byte() {
    let mut console = console_with(0);
    // The fine byte of the pan, on its own.
    console.widgets.push(fader(WidgetId(8), of(SPOT2, 1), 0));
    let mut e = engine_with(console);
    set(&mut e, 10, F_RAW, 1.0);
    set(&mut e, 11, WidgetId(8), 1.0);
    assert_eq!(dmx(&e, 300), 255);
    assert_eq!(held(&e).len(), 2);
    assert_eq!(dmx(&e, 61), 255);
}

#[test]
fn an_unbound_channel_fader_refuses_to_move() {
    let mut console = console_with(0);
    console.widgets[2].props.channel = None;
    let mut e = engine_with(console);
    assert!(matches!(
        err(
            &mut e,
            1,
            Command::WidgetSetValue {
                id: F_RAW,
                value: 1.0
            }
        ),
        CommandError::InvalidValue { .. }
    ));
}

#[test]
fn grand_master_and_blackout_still_rule_a_held_intensity() {
    let mut e = console_engine();
    set(&mut e, 10, F_DIM, 1.0);
    ok(&mut e, 20, Command::SetGrandMaster { level: 0.5 });
    e.tick(20);
    assert_eq!(dmx(&e, 1), 128);
    ok(&mut e, 30, Command::SetBlackout { on: true });
    e.tick(30);
    assert_eq!(dmx(&e, 1), 0);
}

#[test]
fn a_held_pan_stays_inside_the_position_limits() {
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
    let mut e = engine(show);
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: console_with(1000),
        },
    );
    let (min, max) = klight_fixtures::convert::limits_to_dmx(
        Orientation::default(),
        &e.show().fixtures[4].position_limits.unwrap(),
        540.0,
        270.0,
    )
    .0;
    for (value, bound) in [(1.0, max), (0.0, min)] {
        set(&mut e, 10 * MS, F_PAN, value);
        assert!(word(&e, 40).abs_diff(bound) <= 1);
    }
    ok(
        &mut e,
        20 * MS,
        Command::ReleaseWidgetChannels { widget: F_PAN },
    );
    for step in 0..=110u64 {
        e.tick((20 + step * 10) * MS);
        assert!((min..=max).contains(&word(&e, 40)), "step {step}");
    }
}

fn desk(address: u16, value: Option<u8>) -> Command {
    Command::SetChannel {
        universe: U1,
        address,
        value,
    }
}

#[test]
fn the_last_one_to_touch_a_channel_wins() {
    let mut e = console_engine();
    ok(&mut e, 1, desk(1, Some(10)));
    set(&mut e, 2, F_DIM, 1.0);
    assert_eq!(dmx(&e, 1), 255);
    assert_eq!(held(&e)[0].widget, Some(F_DIM));
    ok(&mut e, 3, desk(1, Some(20)));
    e.tick(3);
    assert_eq!(dmx(&e, 1), 20);
    assert_eq!(held(&e)[0].widget, None);
    let f = state(&e, F_DIM);
    assert!(!f.taken);
    assert_eq!(f.releases, 1);
    // The group fader takes it from the desk, then the single one from it:
    // the group fader still holds its other member.
    set(&mut e, 4, F_GROUP, 0.5);
    set(&mut e, 5, F_DIM, 1.0);
    assert_eq!(taken(&e), vec![F_DIM, F_GROUP]);
    assert_eq!((dmx(&e, 1), dmx(&e, 2)), (255, 128));
}

#[test]
fn releasing_in_the_simple_desk_frees_the_fader() {
    for command in [
        desk(1, None),
        Command::ClearChannels { universe: Some(U1) },
        Command::ClearChannels { universe: None },
        Command::ProgrammerClear,
    ] {
        let mut e = engine_with(console_with(5000));
        set(&mut e, 1, F_DIM, 1.0);
        ok(&mut e, 2, command);
        e.tick(2);
        assert_eq!(dmx(&e, 1), 0, "at once, with no fade");
        assert!(!state(&e, F_DIM).taken);
        assert_eq!(state(&e, F_DIM).releases, 1);
    }
}

#[test]
fn the_desk_releases_both_bytes_of_a_16_bit_fader() {
    for address in [40, 41] {
        let mut e = console_engine();
        set(&mut e, 1, F_PAN, 1.0);
        ok(&mut e, 2, desk(address, None));
        e.tick(2);
        assert!(held(&e).is_empty());
        assert!(!state(&e, F_PAN).taken);
    }
}

#[test]
fn the_desk_setting_one_byte_of_a_pair_keeps_the_other_with_the_fader() {
    let mut e = console_engine();
    set(&mut e, 1, F_PAN, 1.0);
    ok(&mut e, 2, desk(41, Some(7)));
    e.tick(2);
    assert_eq!((dmx(&e, 40), dmx(&e, 41)), (255, 7));
    assert!(state(&e, F_PAN).taken);
    release(&mut e, 3, F_PAN);
    assert_eq!(held(&e).len(), 1, "the desk byte stays");
    assert_eq!(dmx(&e, 41), 7);
}

#[test]
fn a_bank_releases_its_faders_and_release_all_every_fader() {
    for (command, left) in [
        (
            Command::ReleaseWidgetChannels { widget: BANK },
            vec![F_GROUP, F_RAW],
        ),
        (
            Command::WidgetPress { id: RELEASE_BANK },
            vec![F_GROUP, F_RAW],
        ),
        (Command::ReleaseAllWidgetChannels, vec![]),
        (Command::WidgetPress { id: RELEASE_ALL }, vec![]),
    ] {
        let mut e = console_engine();
        for (i, id) in [F_GROUP, F_DIM, F_PAN, F_RAW].into_iter().enumerate() {
            set(&mut e, i as u64, id, 1.0);
        }
        ok(&mut e, 10, desk(400, Some(9)));
        ok(&mut e, 11, command.clone());
        e.tick(11);
        assert_eq!(taken(&e), left, "{command:?}");
        assert_eq!(dmx(&e, 400), 9, "the desk channel stays: {command:?}");
    }
}

#[test]
fn releasing_a_frame_reaches_every_page_and_nested_frame() {
    let console = VirtualConsole {
        widgets: vec![frame(
            BANK,
            2,
            vec![fader(F_DIM, of(DIM1, 0), 0), {
                let mut inner = frame(WidgetId(9), 1, vec![fader(F_RAW, raw(300), 0)]);
                inner.props.page = 1;
                inner
            }],
        )],
    };
    let mut e = engine_with(console);
    set(&mut e, 1, F_DIM, 1.0);
    ok(&mut e, 2, Command::FramePageNext { frame: BANK });
    set(&mut e, 3, F_RAW, 1.0);
    // The first fader is on a hidden page: it cannot be moved, only released.
    assert!(matches!(
        err(
            &mut e,
            4,
            Command::WidgetSetValue {
                id: F_DIM,
                value: 0.5
            }
        ),
        CommandError::InvalidValue { .. }
    ));
    release(&mut e, 5, BANK);
    assert!(taken(&e).is_empty());
}

#[test]
fn releasing_something_that_holds_no_channels_is_an_error() {
    let mut e = console_engine();
    assert!(matches!(
        err(
            &mut e,
            1,
            Command::ReleaseWidgetChannels {
                widget: RELEASE_ALL
            }
        ),
        CommandError::InvalidValue { .. }
    ));
    assert!(matches!(
        err(
            &mut e,
            1,
            Command::ReleaseWidgetChannels {
                widget: WidgetId(99)
            }
        ),
        CommandError::NotFound { .. }
    ));
}

#[test]
fn faders_work_in_show_mode() {
    let mut e = console_engine();
    ok(
        &mut e,
        1,
        Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        },
    );
    set(&mut e, 2, F_DIM, 1.0);
    assert_eq!(dmx(&e, 1), 255);
    release(&mut e, 3, F_DIM);
    ok(&mut e, 4, Command::ReleaseAllWidgetChannels);
    assert_eq!(e.snapshot().undo_depth, 1);
}

#[test]
fn automation_cannot_release_a_fader_the_operator_holds() {
    let mut e = console_engine();
    set(&mut e, 1, F_DIM, 1.0);
    let auto = |command| CommandEnvelope {
        id: 0,
        source: CommandSource::Automation {
            name: "sync".into(),
        },
        command,
    };
    for command in [
        Command::ReleaseWidgetChannels { widget: F_DIM },
        Command::ReleaseWidgetChannels { widget: BANK },
        Command::ReleaseAllWidgetChannels,
    ] {
        assert_eq!(
            e.apply(2, auto(command)).result,
            Err(CommandError::Overridden)
        );
    }
    assert!(state(&e, F_DIM).taken);
}

#[test]
fn changing_what_a_taken_fader_drives_releases_it() {
    type Change = fn(&mut VirtualConsole);
    let changes: [Change; 3] = [
        |c| c.widgets[2].props.channel = Some(raw(301)),
        |c| {
            c.widgets[2].kind = WidgetKind::Slider {
                mode: SliderMode::Playback,
            }
        },
        |c| {
            c.widgets.remove(2);
        },
    ];
    for change in changes {
        let mut e = console_engine();
        set(&mut e, 1, F_RAW, 1.0);
        let mut console = console_with(0);
        change(&mut console);
        ok(&mut e, 2, Command::SetVirtualConsole { console });
        e.tick(2);
        assert!(held(&e).is_empty());
        assert_eq!(dmx(&e, 300), 0);
    }
}

#[test]
fn an_unrelated_edit_keeps_a_fader_taken() {
    let mut e = console_engine();
    set(&mut e, 1, F_DIM, 1.0);
    let mut console = console_with(0);
    console.widgets[1].props.label = "renamed".into();
    ok(&mut e, 2, Command::SetVirtualConsole { console });
    e.tick(2);
    assert_eq!(taken(&e), vec![F_DIM]);
    assert_eq!(dmx(&e, 1), 255);
}

#[test]
fn a_re_addressed_fixture_keeps_its_binding() {
    let mut e = console_engine();
    set(&mut e, 1, F_DIM, 1.0);
    let mut moved = e.show().fixtures[0].clone();
    moved.address = 200;
    ok(
        &mut e,
        2,
        Command::PatchFixture {
            fixture: moved,
            force: false,
        },
    );
    e.tick(2);
    assert!(held(&e).is_empty(), "the old address is free");
    assert_eq!(dmx(&e, 1), 0);
    set(&mut e, 3, F_DIM, 1.0);
    assert_eq!(dmx(&e, 200), 255);
}

#[test]
fn loading_a_show_releases_the_faders_and_keeps_the_desk() {
    let mut e = console_engine();
    set(&mut e, 1, F_DIM, 1.0);
    ok(&mut e, 2, desk(400, Some(9)));
    let show = Box::new(e.show().as_ref().clone());
    ok(&mut e, 3, Command::LoadShow { show });
    e.tick(3);
    assert!(taken(&e).is_empty());
    assert_eq!((dmx(&e, 1), dmx(&e, 400)), (0, 9));
}

#[test]
fn a_restart_restores_the_faders_but_not_a_release_under_way() {
    let mut e = engine_with(console_with(5000));
    set(&mut e, 1, F_PAN, 0.25);
    set(&mut e, 2, F_DIM, 0.2);
    set(&mut e, 3, F_RAW, 1.0);
    ok(&mut e, 4, Command::ReleaseWidgetChannels { widget: F_RAW });
    e.tick(4);
    let saved = e.snapshot().state;

    let mut restarted = engine(e.show().as_ref().clone());
    assert!(restarted.restore(0, &saved).is_empty());
    restarted.tick(0);
    assert_eq!(taken(&restarted), vec![F_DIM, F_PAN]);
    assert_eq!(state(&restarted, F_DIM).level, 0.2);
    assert_eq!(dmx(&restarted, 1), 51);
    assert_eq!(word(&restarted, 40), 16384);
    assert_eq!(dmx(&restarted, 300), 0);
    // Still one 16-bit value: releasing it fades it whole, to a scene that
    // puts the pan at the start of its range.
    let position = AttributeValue::Position {
        pan: -270.0,
        tilt: 0.0,
    };
    let function = scene(90, vec![explicit(fixture(SPOT1), position)], 0);
    let id = function.id;
    ok(&mut restarted, 0, Command::SetFunction { function });
    ok(&mut restarted, 0, Command::StartFunction { id });
    ok(
        &mut restarted,
        0,
        Command::ReleaseWidgetChannels { widget: F_PAN },
    );
    restarted.tick(2500 * MS);
    assert!(word(&restarted, 40).abs_diff(8192) <= 200);
}

#[test]
fn the_core_publishes_what_a_fader_would_have_to_catch() {
    let mut e = engine_with(console_with(1000));
    assert_eq!(below(&e, F_DIM), 0.0);
    scene_below(&mut e, 0.4);
    e.tick(2);
    assert!((below(&e, F_DIM) - 0.4).abs() < 0.005);
    assert!((below(&e, F_PAN) - 0.5).abs() < 0.001);
    // Before the grand master and blackout, which apply to the fader too.
    ok(&mut e, 3, Command::SetGrandMaster { level: 0.5 });
    ok(&mut e, 3, Command::SetBlackout { on: true });
    e.tick(3);
    assert!((below(&e, F_DIM) - 0.4).abs() < 0.005);
    ok(&mut e, 4, Command::SetBlackout { on: false });
    // While it releases it is what the channel is being given.
    set(&mut e, 10 * MS, F_DIM, 1.0);
    ok(
        &mut e,
        10 * MS,
        Command::ReleaseWidgetChannels { widget: F_DIM },
    );
    e.tick(510 * MS);
    assert!(
        (below(&e, F_DIM) - 0.7).abs() < 0.01,
        "{}",
        below(&e, F_DIM)
    );
}

// ---------------------------------------------------------------- editing

fn bind_error(binding: ChannelBinding) -> bool {
    let mut e = console_engine();
    let mut console = console_with(0);
    console.widgets[2].props.channel = Some(binding);
    matches!(
        e.apply(1, ui(0, Command::SetVirtualConsole { console }))
            .result,
        Err(CommandError::InvalidValue { .. })
    )
}

#[test]
fn a_binding_to_something_unknown_is_refused() {
    assert!(bind_error(of(FixtureId(99), 0)));
    assert!(bind_error(of(DIM1, 1)));
    assert!(bind_error(ChannelBinding::GroupChannel {
        group: GroupId(99),
        attribute: Attribute::Dimmer,
        index: 0,
    }));
    assert!(bind_error(ChannelBinding::GroupChannel {
        group: G_DIMMERS,
        attribute: Attribute::Pan,
        index: 0,
    }));
    assert!(bind_error(ChannelBinding::GroupChannel {
        group: G_DIMMERS,
        attribute: Attribute::Dimmer,
        index: 1,
    }));
    assert!(bind_error(ChannelBinding::Raw {
        universe: UniverseId(9),
        address: 1,
    }));
    assert!(bind_error(raw(0)));
    assert!(bind_error(raw(513)));
}

#[test]
fn removing_what_a_fader_drives_unbinds_it_and_undo_restores_it() {
    let bound = |e: &Engine, id| e.show().virtual_console.find(id).unwrap().props.channel;
    for (command, gone) in [
        (Command::UnpatchFixture { id: DIM1 }, vec![F_DIM]),
        (Command::RemoveGroup { id: G_DIMMERS }, vec![F_GROUP]),
        (
            Command::RemoveUniverse { id: U1 },
            vec![F_DIM, F_PAN, F_RAW],
        ),
    ] {
        let mut e = console_engine();
        ok(&mut e, 1, command);
        for id in [F_DIM, F_PAN, F_GROUP, F_RAW] {
            assert_eq!(bound(&e, id).is_none(), gone.contains(&id), "{id:?}");
        }
        // Another edit of the console goes through.
        let console = e.show().virtual_console.clone();
        ok(&mut e, 2, Command::SetVirtualConsole { console });
        ok(&mut e, 3, Command::Undo);
        ok(&mut e, 4, Command::Undo);
        assert!(bound(&e, F_DIM).is_some());
    }
}

#[test]
fn a_binding_a_patch_change_broke_does_not_block_other_edits() {
    let mut e = console_engine();
    let mut changed = e.show().fixtures[4].clone();
    assert_eq!(changed.id, SPOT1);
    // The spot becomes a one channel dimmer: its pan binding names channel 0,
    // which still exists; bind the zoom first so that it goes away.
    let mut console = console_with(0);
    console.widgets[0].children[1].props.channel = Some(of(SPOT1, 9));
    ok(&mut e, 1, Command::SetVirtualConsole { console });
    let dimmer = e.show().fixtures[0].clone();
    changed.definition = dimmer.definition;
    changed.mode = dimmer.mode;
    ok(
        &mut e,
        2,
        Command::PatchFixture {
            fixture: changed,
            force: false,
        },
    );
    assert!(!e.snapshot().warnings.is_empty());
    let mut console = e.show().virtual_console.clone();
    console.widgets[1].props.label = "renamed".into();
    ok(&mut e, 3, Command::SetVirtualConsole { console });
}
