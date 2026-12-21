//! Golden tests: reference DMX frames in `tests/golden/`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use klight_input::midi::MidiEvent;
use klight_input::InputEvent;
use klight_model::function::{Direction, RunMode};
use klight_model::input_map::{InputMapping, InputMessage, InputTarget};
use klight_model::*;
use klight_sim::golden::{check, run_with_sandbox, SandboxStep, Scenario};
use klight_sim::scenario::*;

fn scenario(name: &str, commands: Vec<(u64, Command)>, samples: Vec<u64>) -> Scenario {
    Scenario {
        name: name.into(),
        show: test_show(),
        commands,
        samples,
        tick_us: 22_727,
    }
}

#[test]
fn golden_scene_fade_and_grand_master() {
    let s = scenario(
        "scene_fade_gm",
        vec![
            (
                0,
                Command::SetFunction {
                    function: scene(
                        1,
                        vec![
                            explicit(group(G_DIMMERS), intensity(1.0)),
                            explicit(fixture(RGBW), intensity(0.8)),
                            explicit(
                                fixture(RGBW),
                                AttributeValue::Color {
                                    color: Color::new(1.0, 0.5, 0.25),
                                },
                            ),
                            explicit(
                                fixture(SPOT1),
                                AttributeValue::Position {
                                    pan: 45.0,
                                    tilt: -30.0,
                                },
                            ),
                            explicit(fixture(SPOT1), intensity(1.0)),
                        ],
                        1000,
                    ),
                },
            ),
            (0, Command::StartFunction { id: FunctionId(1) }),
            (1_500_000, Command::SetGrandMaster { level: 0.5 }),
            (2_000_000, Command::SetBlackout { on: true }),
            (2_500_000, Command::SetBlackout { on: false }),
            (3_000_000, Command::StopFunction { id: FunctionId(1) }),
        ],
        vec![
            0, 250_000, 500_000, 1_000_000, 1_600_000, 2_100_000, 2_600_000, 3_500_000, 4_100_000,
        ],
    );
    check(&s).unwrap();
}

#[test]
fn golden_chaser_and_effects() {
    let s = scenario(
        "chaser_effects",
        vec![
            (0, Command::SetBpm { bpm: 120.0 }),
            (
                0,
                Command::SetFunction {
                    function: scene(1, vec![explicit(fixture(DIM1), intensity(1.0))], 0),
                },
            ),
            (
                0,
                Command::SetFunction {
                    function: scene(2, vec![explicit(fixture(DIM2), intensity(1.0))], 0),
                },
            ),
            (
                0,
                Command::SetFunction {
                    function: Function {
                        id: FunctionId(3),
                        folder: None,
                        name: "chase".into(),
                        kind: FunctionKind::Chaser(Chaser {
                            steps: vec![
                                ChaserStep {
                                    scene: FunctionId(1),
                                    hold: None,
                                    fade: None,
                                },
                                ChaserStep {
                                    scene: FunctionId(2),
                                    hold: None,
                                    fade: None,
                                },
                            ],
                            hold: TimeValue::Beats(1.0),
                            fade: TimeValue::Ms(100),
                            direction: Direction::Forward,
                            run_mode: RunMode::PingPong,
                            ..Default::default()
                        }),
                    },
                },
            ),
            (
                0,
                Command::SetFunction {
                    function: Function {
                        id: FunctionId(4),
                        folder: None,
                        name: "wave".into(),
                        kind: FunctionKind::MatrixEffect(MatrixEffect {
                            group: G_PIXELS,
                            algorithm: MatrixAlgorithm::Wave {
                                color: Color::BLUE,
                                wavelength: 4.0,
                                gap: 0.0,
                            },
                            step: TimeValue::Beats(0.5),
                            direction: Direction::Forward,
                            axis: MatrixAxis::Horizontal,
                            controls: MatrixControls::Color,
                            run_mode: klight_model::function::RunMode::Loop,
                            fade_in: TimeValue::ZERO,
                            fade_out: TimeValue::ZERO,
                        }),
                    },
                },
            ),
            (
                0,
                Command::SetFunction {
                    function: Function {
                        id: FunctionId(5),
                        folder: None,
                        name: "circle".into(),
                        kind: FunctionKind::MovementEffect(MovementEffect {
                            group: G_SPOTS,
                            shape: klight_model::function::MovementShape::Circle,
                            center_pan: 0.0,
                            center_tilt: 0.0,
                            width: 60.0,
                            height: 30.0,
                            period: TimeValue::Ms(2000),
                            phase_spread: 180.0,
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
            ),
            (0, Command::StartFunction { id: FunctionId(3) }),
            (0, Command::StartFunction { id: FunctionId(4) }),
            (0, Command::StartFunction { id: FunctionId(5) }),
        ],
        (0..12).map(|i| i * 250_000).collect(),
    );
    check(&s).unwrap();
}

fn pad_cc(value: u8) -> SandboxStep {
    SandboxStep::Controller {
        device: "pad".into(),
        event: InputEvent::Midi(MidiEvent::ControlChange {
            channel: 0,
            controller: 1,
            value,
        }),
    }
}

/// The live show the sandbox tests run on: a chaser playing, and a fader of
/// a controller mapped to the grand master.
fn live_scenario() -> Scenario {
    let mut s = scenario(
        "sandbox_live",
        vec![
            (0, Command::SetBpm { bpm: 120.0 }),
            (
                0,
                Command::SetFunction {
                    function: scene(1, vec![explicit(fixture(DIM1), intensity(1.0))], 0),
                },
            ),
            (
                0,
                Command::SetFunction {
                    function: scene(2, vec![explicit(fixture(DIM2), intensity(1.0))], 0),
                },
            ),
            (
                0,
                Command::SetFunction {
                    function: Function {
                        id: FunctionId(3),
                        folder: None,
                        name: "chase".into(),
                        kind: FunctionKind::Chaser(Chaser {
                            steps: vec![
                                ChaserStep {
                                    scene: FunctionId(1),
                                    hold: None,
                                    fade: None,
                                },
                                ChaserStep {
                                    scene: FunctionId(2),
                                    hold: None,
                                    fade: None,
                                },
                            ],
                            hold: TimeValue::Beats(1.0),
                            fade: TimeValue::Ms(100),
                            direction: Direction::Forward,
                            run_mode: RunMode::Loop,
                            ..Default::default()
                        }),
                    },
                },
            ),
            (
                0,
                Command::SetMode {
                    mode: OperatingMode::Show,
                    pin: None,
                },
            ),
            (0, Command::StartFunction { id: FunctionId(3) }),
            (3_000_000, Command::SetBlackout { on: true }),
            (3_300_000, Command::SetBlackout { on: false }),
        ],
        vec![
            0, 250_000, 500_000, 800_000, 1_100_000, 1_400_000, 1_700_000, 2_000_000, 2_300_000,
            2_600_000, 3_100_000, 3_600_000, 4_000_000,
        ],
    );
    s.show.input_mappings.push(InputMapping {
        id: MappingId(1),
        device: "pad".into(),
        message: InputMessage::MidiCc {
            channel: 0,
            controller: 1,
        },
        target: InputTarget::GrandMaster,
    });
    s
}

/// SPEC §8.5: a sandbox open and in use changes nothing on the stage. The
/// live frames are the same, sample by sample, as in the run without it,
/// while the sandbox shows its own work (new functions started, the function
/// the live plays stopped, started again, faded and stopped with *Stop all*
/// there, preview and highlight) and a learn on a mapped fader holds the
/// fader back from the live.
#[test]
fn golden_live_output_is_identical_with_a_sandbox_in_use() {
    let s = live_scenario();
    // Without a sandbox: the fader moves the grand master at 3.4 s and 3.5 s
    // (the sandbox lets it go a second after it stopped, at 3.2 s).
    let (without, nothing) =
        run_with_sandbox(&s, &[(3_400_000, pad_cc(127)), (3_500_000, pad_cc(64))]).unwrap();
    assert_eq!(nothing.logged + nothing.held, 0);
    check_frames_are_pinned(&s, &without);

    let new_scene = scene(10, vec![explicit(fixture(RGB), intensity(1.0))], 0);
    let steps = vec![
        (500_000, SandboxStep::Open),
        // New functions, started in the sandbox.
        (
            600_000,
            SandboxStep::User(Command::SetFunction {
                function: new_scene,
            }),
        ),
        (
            650_000,
            SandboxStep::User(Command::StartFunction { id: FunctionId(10) }),
        ),
        // Preview and highlight: only the sandbox sees them.
        (
            700_000,
            SandboxStep::User(Command::SetPreview {
                values: vec![SceneValue {
                    target: Target::Fixture { id: SPOT1 },
                    value: ValueSource::Explicit {
                        value: intensity(1.0),
                    },
                }],
                members: vec![Target::Fixture { id: SPOT1 }],
            }),
        ),
        // What is playing on the live is played in the sandbox only...
        (
            800_000,
            SandboxStep::User(Command::StopFunction { id: FunctionId(3) }),
        ),
        (
            820_000,
            SandboxStep::User(Command::StartFunction { id: FunctionId(3) }),
        ),
        (
            840_000,
            SandboxStep::User(Command::SetFunctionLevel {
                id: FunctionId(3),
                level: 0.3,
            }),
        ),
        // ...and cannot be edited.
        (
            850_000,
            SandboxStep::User(Command::SetFunction {
                function: scene(1, vec![explicit(fixture(DIM1), intensity(0.2))], 0),
            }),
        ),
        // Learn on the mapped fader: it is held back from the live.
        (1_000_000, SandboxStep::LearnBegin),
        (
            1_100_000,
            SandboxStep::LearnCatch {
                device: "pad".into(),
                message: InputMessage::MidiCc {
                    channel: 0,
                    controller: 1,
                },
            },
        ),
        (1_200_000, pad_cc(127)),
        (1_300_000, pad_cc(20)),
        (1_500_000, pad_cc(100)),
        (1_600_000, SandboxStep::LearnEnd),
        // The learn ended but the fader is still travelling: still held.
        (2_100_000, pad_cc(127)),
        (2_200_000, pad_cc(64)),
        (2_400_000, SandboxStep::User(Command::ClearPreview)),
        (2_500_000, SandboxStep::User(Command::StopAll)),
        // Still for a second: let go, it moves the live again.
        (3_400_000, pad_cc(127)),
        (3_500_000, pad_cc(64)),
    ];
    let (with, report) = run_with_sandbox(&s, &steps).unwrap();
    assert_eq!(with, without, "the sandbox changed what is on the stage");
    // And it really was in use.
    assert_eq!(report.logged, 1, "the new function is the one edit");
    assert_eq!(report.refused, 1, "editing what plays is refused");
    assert_eq!(
        report.held, 5,
        "the learned fader is held back, also while it goes on moving after the learn"
    );
    assert_eq!(
        report.delivered, 2,
        "and let go once it has been still for a second"
    );
    assert!(
        report.sandbox_differed > 0,
        "the sandbox shows its own work"
    );
}

fn check_frames_are_pinned(s: &Scenario, frames: &[klight_sim::golden::GoldenFrame]) {
    let path = klight_sim::golden::golden_dir().join(format!("{}.json", s.name));
    if std::env::var_os("KLIGHT_UPDATE_GOLDEN").is_some() || !path.exists() {
        std::fs::write(&path, serde_json::to_string_pretty(frames).unwrap() + "\n").unwrap();
    }
    let expected: Vec<klight_sim::golden::GoldenFrame> =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(expected, frames, "{} differs from its golden file", s.name);
}
