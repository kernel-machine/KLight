//! The tick loop must not allocate after warm-up (SPEC §8.1).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use klight_engine_core::{Engine, EngineConfig};
use klight_model::function::{Direction, MovementShape, RunMode};
use klight_model::vc::{
    ChannelBinding, SliderMode, VirtualConsole, Widget, WidgetKind, WidgetProps,
};
use klight_model::*;
use klight_sim::scenario::*;

struct Counting;

thread_local! {
    static TRACK: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<u64> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if TRACK.with(|t| t.get()) {
            COUNT.with(|c| c.set(c.get() + 1));
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if TRACK.with(|t| t.get()) {
            COUNT.with(|c| c.set(c.get() + 1));
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn count<F: FnOnce()>(f: F) -> u64 {
    COUNT.with(|c| c.set(0));
    TRACK.with(|t| t.set(true));
    f();
    TRACK.with(|t| t.set(false));
    COUNT.with(|c| c.get())
}

#[test]
fn counter_detects_allocations() {
    let n = count(|| {
        let v: Vec<u8> = Vec::with_capacity(10);
        std::hint::black_box(v);
    });
    assert!(n >= 1);
}

/// An engine busy with every kind of playback, effect and fader.
fn loaded_engine() -> Engine {
    let mut e = engine(test_show());
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: scene(
                1,
                vec![
                    explicit(group(G_DIMMERS), intensity(1.0)),
                    explicit(
                        fixture(RGB),
                        AttributeValue::Color {
                            color: Color::new(0.3, 0.6, 0.9),
                        },
                    ),
                    explicit(
                        fixture(SPOT1),
                        AttributeValue::Position {
                            pan: 30.0,
                            tilt: 10.0,
                        },
                    ),
                ],
                60_000,
            ),
        },
    );
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: Function {
                id: FunctionId(2),
                folder: None,
                name: "efx".into(),
                kind: FunctionKind::MovementEffect(MovementEffect {
                    group: G_SPOTS,
                    shape: MovementShape::Eight,
                    center_pan: 0.0,
                    center_tilt: 0.0,
                    width: 40.0,
                    height: 20.0,
                    period: TimeValue::Beats(4.0),
                    phase_spread: 90.0,
                    direction: Direction::Forward,
                    // Every path of the movement: turned, mirrored, back and
                    // forth, added to the scenes, growing in.
                    rotation: 30.0,
                    mirror: MovementMirror::Alternate,
                    run_mode: klight_model::function::RunMode::PingPong,
                    relative: true,
                    area: None,
                    fade_in: TimeValue::Beats(2.0),
                    fade_out: TimeValue::ZERO,
                }),
            },
        },
    );
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: Function {
                id: FunctionId(3),
                folder: None,
                name: "matrix".into(),
                kind: FunctionKind::MatrixEffect(MatrixEffect {
                    group: G_PIXELS,
                    algorithm: MatrixAlgorithm::Text {
                        text: "KLIGHT".into(),
                        color: Color::RED,
                    },
                    period: TimeValue::Ms(3000),
                    direction: Direction::Forward,
                    axis: MatrixAxis::Vertical,
                    controls: MatrixControls::Color,
                    run_mode: klight_model::function::RunMode::PingPong,
                    fade_in: TimeValue::Beats(2.0),
                    fade_out: TimeValue::ZERO,
                }),
            },
        },
    );
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: scene(4, vec![explicit(fixture(DIM1), intensity(1.0))], 0),
        },
    );
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: scene(5, vec![explicit(fixture(DIM2), intensity(1.0))], 0),
        },
    );
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: Function {
                id: FunctionId(6),
                folder: None,
                name: "chase".into(),
                kind: FunctionKind::Chaser(Chaser {
                    steps: vec![
                        ChaserStep {
                            scene: FunctionId(4),
                            hold: None,
                            fade: None,
                        },
                        ChaserStep {
                            scene: FunctionId(5),
                            hold: None,
                            fade: None,
                        },
                    ],
                    hold: TimeValue::Ms(100_000),
                    fade: TimeValue::ZERO,
                    direction: Direction::Forward,
                    run_mode: RunMode::Loop,
                    ..Default::default()
                }),
            },
        },
    );
    // A second chaser, resting on a matrix step.
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: Function {
                id: FunctionId(7),
                folder: None,
                name: "effect chase".into(),
                kind: FunctionKind::Chaser(Chaser {
                    steps: [3, 2]
                        .map(|id| ChaserStep {
                            scene: FunctionId(id),
                            hold: None,
                            fade: None,
                        })
                        .to_vec(),
                    hold: TimeValue::Ms(100_000),
                    fade: TimeValue::ZERO,
                    direction: Direction::Forward,
                    run_mode: RunMode::Loop,
                    ..Default::default()
                }),
            },
        },
    );
    // A collection of scenes and effects, alone and as a chaser step.
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: Function {
                id: FunctionId(8),
                folder: None,
                name: "collection".into(),
                kind: FunctionKind::Collection(Collection {
                    functions: [1, 4, 2, 3].map(FunctionId).to_vec(),
                }),
            },
        },
    );
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: Function {
                id: FunctionId(11),
                folder: None,
                name: "collection chase".into(),
                kind: FunctionKind::Chaser(Chaser {
                    steps: vec![ChaserStep {
                        scene: FunctionId(8),
                        hold: None,
                        fade: None,
                    }],
                    hold: TimeValue::Ms(100_000),
                    fade: TimeValue::ZERO,
                    direction: Direction::Forward,
                    run_mode: RunMode::Loop,
                    ..Default::default()
                }),
            },
        },
    );
    // The other shapes of the movement, running together with the first.
    for (id, shape) in [
        (12, MovementShape::Polygon { sides: 5 }),
        (13, MovementShape::Sine { periods: 3 }),
        (14, MovementShape::Fan { hold: 20 }),
    ] {
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: Function {
                    id: FunctionId(id),
                    folder: None,
                    name: "shape".into(),
                    kind: FunctionKind::MovementEffect(MovementEffect {
                        group: G_SPOTS,
                        shape,
                        center_pan: 0.0,
                        center_tilt: 0.0,
                        width: 40.0,
                        height: 20.0,
                        period: TimeValue::Beats(4.0),
                        phase_spread: 90.0,
                        direction: Direction::Forward,
                        rotation: 0.0,
                        mirror: MovementMirror::None,
                        run_mode: klight_model::function::RunMode::Loop,
                        relative: false,
                        area: None,
                        fade_in: TimeValue::ZERO,
                        fade_out: TimeValue::ZERO,
                    }),
                },
            },
        );
    }
    // A wide chase out from the center of the grid.
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: Function {
                id: FunctionId(15),
                folder: None,
                name: "rings".into(),
                kind: FunctionKind::MatrixEffect(MatrixEffect {
                    group: G_PIXELS,
                    algorithm: MatrixAlgorithm::Chase {
                        color: Color::RED,
                        background: Color::BLACK,
                        width: 3,
                    },
                    period: TimeValue::Ms(2000),
                    direction: Direction::Forward,
                    axis: MatrixAxis::Radial,
                    controls: MatrixControls::Color,
                    run_mode: klight_model::function::RunMode::Loop,
                    fade_in: TimeValue::ZERO,
                    fade_out: TimeValue::ZERO,
                }),
            },
        },
    );
    // A movement on an area, with the focus gliding through the whole run.
    ok(
        &mut e,
        0,
        Command::AddArea {
            name: "Room".into(),
        },
    );
    let room = klight_model::AreaId(1);
    for (fixture, center_pan) in [(SPOT1, 10.0), (SPOT2, -30.0)] {
        ok(
            &mut e,
            0,
            Command::SetAreaCalibration {
                fixture,
                area: room,
                calibration: Some(klight_model::AreaCalibration {
                    center_pan,
                    center_tilt: -10.0,
                    half_pan: 40.0,
                    half_tilt: 20.0,
                }),
            },
        );
    }
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: Function {
                id: FunctionId(16),
                folder: None,
                name: "room".into(),
                kind: FunctionKind::MovementEffect(MovementEffect {
                    group: G_SPOTS,
                    shape: MovementShape::Circle,
                    center_pan: 0.0,
                    center_tilt: 0.0,
                    width: 0.8,
                    height: 0.8,
                    period: TimeValue::Beats(4.0),
                    phase_spread: 90.0,
                    direction: Direction::Forward,
                    rotation: 0.0,
                    mirror: MovementMirror::None,
                    run_mode: klight_model::function::RunMode::Loop,
                    relative: false,
                    area: Some(room),
                    fade_in: TimeValue::ZERO,
                    fade_out: TimeValue::ZERO,
                }),
            },
        },
    );
    ok(
        &mut e,
        0,
        Command::SetAreaFocus {
            area: room,
            x: 0.4,
            y: -0.3,
            zoom: 0.2,
            glide: TimeValue::Ms(120_000),
        },
    );
    for id in [1, 2, 3, 6, 7, 8, 11, 12, 13, 14, 15, 16] {
        ok(&mut e, 0, Command::StartFunction { id: FunctionId(id) });
    }
    ok(
        &mut e,
        0,
        Command::ProgrammerSet {
            target: fixture(RGBW),
            value: intensity(0.5),
        },
    );

    ok(
        &mut e,
        0,
        Command::SetChannel {
            universe: U1,
            address: 300,
            value: Some(9),
        },
    );
    ok(
        &mut e,
        0,
        Command::SetChannel {
            universe: U1,
            address: 1,
            value: Some(200),
        },
    );

    // Channel faders: one held, one releasing through the whole run (a 16-bit
    // channel, over the scenes and effects), one releasing a group.
    let fader = |id, channel| Widget {
        id: WidgetId(id),
        kind: WidgetKind::Slider {
            mode: SliderMode::Channel,
        },
        props: WidgetProps {
            channel: Some(channel),
            release_fade: TimeValue::Ms(120_000),
            ..WidgetProps::default()
        },
        function: None,
        children: Vec::new(),
    };
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![
                    fader(
                        1,
                        ChannelBinding::Raw {
                            universe: U1,
                            address: 400,
                        },
                    ),
                    fader(
                        2,
                        ChannelBinding::FixtureChannel {
                            fixture: SPOT1,
                            channel: 0,
                        },
                    ),
                    fader(
                        3,
                        ChannelBinding::GroupChannel {
                            group: G_DIMMERS,
                            attribute: Attribute::Dimmer,
                            index: 0,
                        },
                    ),
                ],
            },
        },
    );
    for id in 1..=3 {
        ok(
            &mut e,
            0,
            Command::WidgetSetValue {
                id: WidgetId(id),
                value: 0.75,
            },
        );
    }
    for id in [2, 3] {
        ok(
            &mut e,
            0,
            Command::ReleaseWidgetChannels {
                widget: WidgetId(id),
            },
        );
    }

    e
}

#[test]
fn steady_state_tick_does_not_allocate() {
    let mut e = loaded_engine();
    // Warm-up.
    let mut t = 0u64;
    for _ in 0..10 {
        t += 22_727;
        e.tick(t);
    }
    // Steady state: fades running, effects moving, no commands.
    let n = count(|| {
        for _ in 0..2000 {
            t += 22_727;
            e.tick(t);
        }
    });
    assert_eq!(n, 0, "tick allocated {n} times");
}

/// SPEC §8.5: with a sandbox open and in use, the tick of the live and the
/// tick of the sandbox do not allocate either.
#[test]
fn tick_with_a_sandbox_open_does_not_allocate() {
    use klight_engine_core::sandbox::Sandbox;
    let mut live = loaded_engine();
    ok(
        &mut live,
        0,
        Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        },
    );
    let mut t = 0u64;
    live.tick(t);
    let mut sb = Sandbox::open(&live, t);
    let active = live.runtime_state();
    // The user works in the sandbox: a new function, started, and a preview.
    for command in [
        Command::SetFunction {
            function: scene(40, vec![explicit(fixture(RGBW), intensity(0.6))], 40_000),
        },
        Command::StartFunction { id: FunctionId(40) },
        Command::SetPreview {
            values: vec![explicit(fixture(SPOT1), intensity(1.0))],
            members: vec![fixture(SPOT1)],
        },
    ] {
        let r = sb.apply(
            t,
            &active,
            CommandEnvelope {
                id: 1,
                source: CommandSource::LocalUi,
                command,
            },
        );
        assert!(r.result.is_ok(), "{r:?}");
    }
    for _ in 0..10 {
        t += 22_727;
        live.tick(t);
        sb.tick(t);
    }
    let n = count(|| {
        for _ in 0..2000 {
            t += 22_727;
            live.tick(t);
            sb.tick(t);
        }
    });
    assert_eq!(n, 0, "ticks with a sandbox open allocated {n} times");
}

/// Paused, resumed, restarted and stepped playbacks tick without allocating
/// too (the commands themselves may; the ticks after them may not).
#[test]
fn paused_and_stepped_playbacks_do_not_allocate_in_the_tick() {
    use klight_model::vc::ButtonAction;
    let mut e = engine(test_show());
    for (id, d) in [(4, DIM1), (5, DIM2)] {
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: scene(id, vec![explicit(fixture(d), intensity(1.0))], 0),
            },
        );
    }
    let chase = |hold| {
        FunctionKind::Chaser(Chaser {
            steps: [4, 5]
                .map(|id| ChaserStep {
                    scene: FunctionId(id),
                    hold: None,
                    fade: None,
                })
                .to_vec(),
            hold,
            // No fade: a step that fades its scene out allocates while it
            // does (also when it is not a button that moved it).
            fade: TimeValue::ZERO,
            direction: Direction::Forward,
            run_mode: RunMode::Loop,
            ..Default::default()
        })
    };
    let effect = FunctionKind::MatrixEffect(MatrixEffect {
        group: G_PIXELS,
        algorithm: MatrixAlgorithm::Chase {
            color: Color::RED,
            background: Color::BLACK,
            width: 1,
        },
        period: TimeValue::Beats(4.0),
        direction: Direction::Forward,
        axis: MatrixAxis::Horizontal,
        controls: MatrixControls::Color,
        run_mode: RunMode::Loop,
        fade_in: TimeValue::ZERO,
        fade_out: TimeValue::ZERO,
    });
    for (id, kind) in [
        (6, chase(TimeValue::Ms(100_000))),
        (7, chase(TimeValue::Beats(200.0))),
        (8, effect),
    ] {
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: Function {
                    id: FunctionId(id),
                    folder: None,
                    name: "f".into(),
                    kind,
                },
            },
        );
    }
    let button = |id, action, function| Widget {
        id: WidgetId(id),
        kind: WidgetKind::Button { action },
        props: WidgetProps::default(),
        function: Some(FunctionId(function)),
        children: Vec::new(),
    };
    let mut widgets = Vec::new();
    for (n, f) in [6, 7, 8].into_iter().enumerate() {
        let n = n as u32 * 10;
        widgets.push(button(n + 1, ButtonAction::Pause, f));
        widgets.push(button(n + 2, ButtonAction::Restart, f));
        widgets.push(button(n + 3, ButtonAction::Next, f));
    }
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole { widgets },
        },
    );
    let mut t = 0u64;
    for f in [6, 7, 8] {
        ok(&mut e, t, Command::StartFunction { id: FunctionId(f) });
    }
    let press = |e: &mut klight_engine_core::Engine, t, id| {
        ok(e, t, Command::WidgetPress { id: WidgetId(id) });
        ok(e, t, Command::WidgetRelease { id: WidgetId(id) });
    };
    for _ in 0..10 {
        t += 22_727;
        e.tick(t);
    }
    // The first tick after a command publishes the new state, which may
    // allocate; the ones after it are the steady state.
    let ticks = |e: &mut klight_engine_core::Engine, t: &mut u64, n| {
        *t += 22_727;
        e.tick(*t);
        count(|| {
            for _ in 0..n {
                *t += 22_727;
                e.tick(*t);
            }
        })
    };
    let mut allocations = 0;
    // Holds outlast the run: a chaser stepping on its own is not what is
    // measured here. Running, then paused, resumed, restarted and stepped, again and
    // again, long enough for steps and cycles to come round.
    for _ in 0..3 {
        allocations += ticks(&mut e, &mut t, 100);
        for n in [1, 11, 21] {
            press(&mut e, t, n);
        }
        allocations += ticks(&mut e, &mut t, 300);
        for n in [1, 11, 21] {
            press(&mut e, t, n);
        }
        allocations += ticks(&mut e, &mut t, 100);
        // An effect has no steps to go through.
        for n in [3, 13, 2, 12, 22] {
            press(&mut e, t, n);
        }
        allocations += ticks(&mut e, &mut t, 300);
    }
    assert_eq!(allocations, 0, "tick allocated {allocations} times");
}

#[test]
fn applied_and_fading_palettes_do_not_allocate_in_the_tick() {
    use klight_model::palette::{Palette, PaletteKind};
    use klight_model::vc::ButtonAction;
    let mut e = engine(test_show());
    let base = scene(
        1,
        vec![
            explicit(group(G_PIXELS), intensity(1.0)),
            explicit(group(G_DIMMERS), intensity(0.3)),
        ],
        0,
    );
    ok(&mut e, 0, Command::SetFunction { function: base });
    ok(&mut e, 0, Command::StartFunction { id: FunctionId(1) });
    let palettes = [
        (
            1,
            PaletteKind::Color,
            AttributeValue::Color { color: Color::RED },
        ),
        (
            2,
            PaletteKind::Color,
            AttributeValue::Color { color: Color::BLUE },
        ),
        (3, PaletteKind::Intensity, intensity(0.8)),
        (
            4,
            PaletteKind::Position,
            AttributeValue::Position {
                pan: 90.0,
                tilt: 45.0,
            },
        ),
    ];
    for (id, kind, value) in palettes {
        let palette = Palette {
            id: PaletteId(id),
            name: format!("p{id}"),
            kind,
            generic: vec![value],
            per_fixture: vec![],
        };
        ok(&mut e, 0, Command::SetPalette { palette });
    }
    let groups = [G_PIXELS, G_PIXELS, G_DIMMERS, G_SPOTS];
    let widgets = (1..=4u32)
        .zip(groups)
        .map(|(id, group)| Widget {
            id: WidgetId(id),
            kind: WidgetKind::Button {
                action: ButtonAction::Palette,
            },
            props: WidgetProps {
                palette: Some(PaletteId(id)),
                group: Some(group),
                fade: TimeValue::Ms(2000),
                ..WidgetProps::default()
            },
            function: None,
            children: Vec::new(),
        })
        .collect();
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole { widgets },
        },
    );
    let press = |e: &mut klight_engine_core::Engine, t, id| {
        ok(e, t, Command::WidgetPress { id: WidgetId(id) });
        ok(e, t, Command::WidgetRelease { id: WidgetId(id) });
    };
    let mut t = 0u64;
    // Every button pressed once beforehand: the live list has its room.
    for id in 1..=4 {
        press(&mut e, t, id);
    }
    for _ in 0..10 {
        t += 22_727;
        e.tick(t);
    }
    let ticks = |e: &mut klight_engine_core::Engine, t: &mut u64, n| {
        *t += 22_727;
        e.tick(*t);
        count(|| {
            for _ in 0..n {
                *t += 22_727;
                e.tick(*t);
            }
        })
    };
    let mut allocations = 0;
    // Fading in, applied, fading out, removed, again and again, and pressed
    // again in another order (the last one pressed wins).
    for round in 0..3u32 {
        allocations += ticks(&mut e, &mut t, 40);
        for id in [2, 1, 4, 3] {
            press(&mut e, t, id);
        }
        allocations += ticks(&mut e, &mut t, 40);
        allocations += ticks(&mut e, &mut t, 100);
        for id in [1, 2, 3, 4].into_iter().skip(round as usize % 2) {
            press(&mut e, t, id);
        }
        allocations += ticks(&mut e, &mut t, 150);
    }
    assert_eq!(allocations, 0, "tick allocated {allocations} times");
}

#[test]
fn faster_slower_and_overridden_effects_do_not_allocate_in_the_tick() {
    use klight_model::function::MovementShape;
    let mut e = engine(test_show());
    let matrix = |algorithm| {
        FunctionKind::MatrixEffect(MatrixEffect {
            group: G_PIXELS,
            algorithm,
            period: TimeValue::Beats(4.0),
            direction: Direction::Forward,
            axis: MatrixAxis::Horizontal,
            controls: MatrixControls::Color,
            run_mode: RunMode::Loop,
            fade_in: TimeValue::ZERO,
            fade_out: TimeValue::ZERO,
        })
    };
    let fan = FunctionKind::MovementEffect(MovementEffect {
        group: G_SPOTS,
        shape: MovementShape::Fan { hold: 10 },
        center_pan: 0.0,
        center_tilt: 0.0,
        width: 40.0,
        height: 20.0,
        period: TimeValue::Ms(1500),
        phase_spread: 0.0,
        direction: Direction::Forward,
        rotation: 0.0,
        mirror: MovementMirror::None,
        run_mode: RunMode::Loop,
        relative: false,
        area: None,
        fade_in: TimeValue::ZERO,
        fade_out: TimeValue::ZERO,
    });
    let chase = matrix(MatrixAlgorithm::Chase {
        color: Color::RED,
        background: Color::BLACK,
        width: 1,
    });
    let text = matrix(MatrixAlgorithm::Text {
        text: "kLight".into(),
        color: Color::RED,
    });
    let rainbow = matrix(MatrixAlgorithm::Rainbow { spread: 1.0 });
    for (id, kind) in [(2, fan), (3, chase), (4, text), (5, rainbow)] {
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: Function {
                    id: FunctionId(id),
                    folder: None,
                    name: "fx".into(),
                    kind,
                },
            },
        );
    }
    let set = |e: &mut klight_engine_core::Engine, id, value| {
        ok(
            e,
            0,
            Command::SetEffectOverride {
                id: FunctionId(id),
                value,
            },
        );
    };
    set(&mut e, 2, EffectOverride::Opening(1.5));
    set(&mut e, 2, EffectOverride::Size(0.7));
    set(&mut e, 3, EffectOverride::Color1(Color::GREEN));
    set(&mut e, 3, EffectOverride::Color2(Color::BLUE));
    set(&mut e, 3, EffectOverride::ChaseWidth(2));
    set(&mut e, 3, EffectOverride::Level(0.5));
    set(&mut e, 4, EffectOverride::Color1(Color::BLUE));
    set(&mut e, 5, EffectOverride::Spread(3.0));
    let mut t = 0u64;
    for id in 2..=5 {
        ok(&mut e, t, Command::StartFunction { id: FunctionId(id) });
    }
    let ticks = |e: &mut klight_engine_core::Engine, t: &mut u64, n| {
        *t += 22_727;
        e.tick(*t);
        count(|| {
            for _ in 0..n {
                *t += 22_727;
                e.tick(*t);
            }
        })
    };
    ticks(&mut e, &mut t, 10);
    let mut allocations = 0;
    for speed in [2.0, 0.25, 16.0, 1.0] {
        for id in 2..=5 {
            ok(
                &mut e,
                t,
                Command::SetFunctionSpeed {
                    id: FunctionId(id),
                    speed,
                },
            );
        }
        allocations += ticks(&mut e, &mut t, 200);
    }
    assert_eq!(allocations, 0, "tick allocated {allocations} times");
}

/// Link reports arrive fifty times a second in the tick thread: following them
/// allocates nothing, neither in the command nor in the ticks.
#[test]
fn following_link_does_not_allocate_in_the_tick() {
    let config = EngineConfig {
        link_available: true,
        ..EngineConfig::default()
    };
    let mut e = Engine::new(test_show(), config);
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: Function {
                id: FunctionId(1),
                folder: None,
                name: "fx".into(),
                kind: FunctionKind::MatrixEffect(MatrixEffect {
                    group: G_PIXELS,
                    algorithm: MatrixAlgorithm::Rainbow { spread: 1.0 },
                    period: TimeValue::Beats(4.0),
                    direction: Direction::Forward,
                    axis: MatrixAxis::Horizontal,
                    controls: MatrixControls::Color,
                    run_mode: RunMode::Loop,
                    fade_in: TimeValue::ZERO,
                    fade_out: TimeValue::ZERO,
                }),
            },
        },
    );
    ok(&mut e, 0, Command::StartFunction { id: FunctionId(1) });
    ok(
        &mut e,
        0,
        Command::SetTempoSource {
            source: SyncSource::Link,
        },
    );
    let report = |e: &mut Engine, t: u64| {
        // The session is a bit ahead and drifting: every report corrects it.
        let r = e.apply(
            t,
            CommandEnvelope {
                id: 0,
                source: CommandSource::TimeSource {
                    name: String::new(),
                },
                command: Command::LinkTempo {
                    bpm: 128.0,
                    beat: 0.1 + t as f64 * 128.01 / 60e6,
                    at_us: t,
                },
            },
        );
        assert!(r.result.is_ok());
        e.tick(t);
    };
    let mut t = 0u64;
    for _ in 0..50 {
        t += 22_727;
        report(&mut e, t);
    }
    let n = count(|| {
        for _ in 0..2000 {
            t += 22_727;
            report(&mut e, t);
        }
    });
    assert_eq!(n, 0, "following Link allocated {n} times");
}

/// OS2L beats are applied in the tick thread: following them allocates
/// nothing, neither in the command nor in the ticks.
#[test]
fn following_os2l_does_not_allocate_in_the_tick() {
    let config = EngineConfig {
        link_available: true,
        ..EngineConfig::default()
    };
    let mut e = Engine::new(test_show(), config);
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: Function {
                id: FunctionId(1),
                folder: None,
                name: "fx".into(),
                kind: FunctionKind::MatrixEffect(MatrixEffect {
                    group: G_PIXELS,
                    algorithm: MatrixAlgorithm::Rainbow { spread: 1.0 },
                    period: TimeValue::Beats(4.0),
                    direction: Direction::Forward,
                    axis: MatrixAxis::Horizontal,
                    controls: MatrixControls::Color,
                    run_mode: RunMode::Loop,
                    fade_in: TimeValue::ZERO,
                    fade_out: TimeValue::ZERO,
                }),
            },
        },
    );
    ok(&mut e, 0, Command::StartFunction { id: FunctionId(1) });
    ok(
        &mut e,
        0,
        Command::SetTempoSource {
            source: SyncSource::Os2l,
        },
    );
    let report = |e: &mut Engine, t: u64| {
        // The session is a bit ahead and drifting: every report corrects it.
        let r = e.apply(
            t,
            CommandEnvelope {
                id: 0,
                source: CommandSource::TimeSource {
                    name: String::new(),
                },
                command: Command::Os2lBeat {
                    bpm: 128.0,
                    // Never quite where the clock is: every report corrects it.
                    pos: (t * 128 / 60_000_000) as i64,
                    change: false,
                    at_us: t,
                },
            },
        );
        assert!(r.result.is_ok());
        e.tick(t);
    };
    let mut t = 0u64;
    for _ in 0..50 {
        t += 22_727;
        report(&mut e, t);
    }
    let n = count(|| {
        for _ in 0..2000 {
            t += 22_727;
            report(&mut e, t);
        }
    });
    assert_eq!(n, 0, "following OS2L allocated {n} times");
}

/// Shuffling a chaser adds no allocation to the tick. A chaser that steps on
/// its own publishes a new state at every step (which allocates, as after any
/// command), so the count is compared with the same chaser unshuffled: the
/// random order, reshuffled at every pass, costs nothing more.
#[test]
fn a_shuffled_chaser_allocates_no_more_than_an_ordered_one() {
    let run = |shuffle: bool| {
        let mut e = engine(test_show());
        for (id, d) in [(4, DIM1), (5, DIM2), (9, RGB)] {
            ok(
                &mut e,
                0,
                Command::SetFunction {
                    function: scene(id, vec![explicit(fixture(d), intensity(1.0))], 0),
                },
            );
        }
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: Function {
                    id: FunctionId(6),
                    folder: None,
                    name: "chase".into(),
                    kind: FunctionKind::Chaser(Chaser {
                        steps: [4, 5, 9, 4, 5]
                            .map(|id| ChaserStep {
                                scene: FunctionId(id),
                                hold: None,
                                fade: None,
                            })
                            .to_vec(),
                        hold: TimeValue::Beats(0.25),
                        shuffle,
                        ..Default::default()
                    }),
                },
            },
        );
        ok(&mut e, 0, Command::SetBpm { bpm: 120.0 });
        ok(&mut e, 0, Command::StartFunction { id: FunctionId(6) });
        let mut t = 0u64;
        // Warm-up: the pool of scene instances fills up.
        for _ in 0..400 {
            t += 22_727;
            e.tick(t);
        }
        // 5 steps of 125 ms: a pass every 0.6 s, so about 20 passes here.
        count(|| {
            for _ in 0..600 {
                t += 22_727;
                e.tick(t);
            }
        })
    };
    let (ordered, shuffled) = (run(false), run(true));
    assert!(
        shuffled <= ordered,
        "shuffled: {shuffled} allocations, ordered: {ordered}"
    );
}

/// A change by hand that waits for its beat costs nothing while it waits.
#[test]
fn an_armed_change_does_not_allocate_while_it_waits() {
    use klight_model::function::ChaserAdvance;
    use klight_model::vc::ButtonAction;
    let mut e = engine(test_show());
    for (id, d) in [(4, DIM1), (5, DIM2)] {
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: scene(id, vec![explicit(fixture(d), intensity(1.0))], 0),
            },
        );
    }
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: Function {
                id: FunctionId(6),
                folder: None,
                name: "chase".into(),
                kind: FunctionKind::Chaser(Chaser {
                    steps: [4, 5]
                        .map(|id| ChaserStep {
                            scene: FunctionId(id),
                            hold: None,
                            fade: None,
                        })
                        .to_vec(),
                    hold: TimeValue::Beats(1.0),
                    advance: ChaserAdvance::Manual,
                    shuffle: true,
                    quantize: Some(16.0),
                    ..Default::default()
                }),
            },
        },
    );
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![Widget {
                    id: WidgetId(1),
                    kind: WidgetKind::Button {
                        action: ButtonAction::Next,
                    },
                    props: WidgetProps::default(),
                    function: Some(FunctionId(6)),
                    children: Vec::new(),
                }],
            },
        },
    );
    ok(&mut e, 0, Command::SetBpm { bpm: 120.0 });
    ok(&mut e, 0, Command::StartFunction { id: FunctionId(6) });
    let mut t = 0u64;
    for _ in 0..20 {
        t += 22_727;
        e.tick(t);
    }
    ok(&mut e, t, Command::WidgetPress { id: WidgetId(1) });
    ok(&mut e, t, Command::WidgetRelease { id: WidgetId(1) });
    // The tick that publishes the armed state may allocate; those after it
    // may not (16 beats are 8 s, over 300 ticks of 22.7 ms).
    t += 22_727;
    e.tick(t);
    let allocations = count(|| {
        for _ in 0..300 {
            t += 22_727;
            e.tick(t);
        }
    });
    assert_eq!(allocations, 0, "tick allocated {allocations} times");
}

/// A container chaser of shuffled chasers, changed on the beat, steps through
/// its inner chasers without allocating while it waits (the changes
/// themselves publish a new state, as any command does).
#[test]
fn a_container_of_shuffled_chasers_does_not_allocate_while_it_waits() {
    use klight_model::function::ChaserAdvance;
    use klight_model::vc::ButtonAction;
    let mut e = engine(test_show());
    for (id, d) in [(4, DIM1), (5, DIM2), (9, RGB)] {
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: scene(id, vec![explicit(fixture(d), intensity(1.0))], 0),
            },
        );
    }
    let chase = |id: u32, steps: &[u32], hold: f32, f: &dyn Fn(&mut Chaser)| {
        let mut c = Chaser {
            steps: steps
                .iter()
                .map(|s| ChaserStep {
                    scene: FunctionId(*s),
                    hold: None,
                    fade: None,
                })
                .collect(),
            hold: TimeValue::Beats(hold),
            ..Default::default()
        };
        f(&mut c);
        Function {
            id: FunctionId(id),
            folder: None,
            name: "chase".into(),
            kind: FunctionKind::Chaser(c),
        }
    };
    for f in [
        // Inner chasers with holds that outlast the run.
        chase(20, &[4, 5, 9], 400.0, &|c| c.shuffle = true),
        chase(21, &[5, 9], 400.0, &|_| {}),
        chase(22, &[9, 4, 5, 4], 400.0, &|c| c.shuffle = true),
        chase(23, &[20, 21, 22], 1.0, &|c| {
            c.advance = ChaserAdvance::Manual;
            c.shuffle = true;
            c.quantize = Some(16.0);
            c.fade = TimeValue::ZERO;
        }),
    ] {
        ok(&mut e, 0, Command::SetFunction { function: f });
    }
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![Widget {
                    id: WidgetId(1),
                    kind: WidgetKind::Button {
                        action: ButtonAction::Next,
                    },
                    props: WidgetProps::default(),
                    function: Some(FunctionId(23)),
                    children: Vec::new(),
                }],
            },
        },
    );
    ok(&mut e, 0, Command::SetBpm { bpm: 120.0 });
    ok(&mut e, 0, Command::StartFunction { id: FunctionId(23) });
    let mut t = 0u64;
    for _ in 0..20 {
        t += 22_727;
        e.tick(t);
    }
    let mut allocations = 0;
    // Rounds: just after a bar of 4 (8 s: 16 beats), arm a change and wait
    // for it. The first rounds fill the pool of scene instances (unmeasured);
    // later ones count the ticks while the change waits.
    for round in 0..8 {
        t = (t / 8_000_000 + 1) * 8_000_000 + 100_000;
        e.tick(t);
        ok(&mut e, t, Command::WidgetPress { id: WidgetId(1) });
        ok(&mut e, t, Command::WidgetRelease { id: WidgetId(1) });
        t += 22_727;
        e.tick(t);
        let waited = count(|| {
            for _ in 0..300 {
                t += 22_727;
                e.tick(t);
            }
        });
        if round >= 4 {
            allocations += waited;
        }
    }
    assert_eq!(allocations, 0, "tick allocated {allocations} times");
}
