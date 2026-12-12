//! The sandbox (SPEC §8.5): a second engine that follows the live, edits like
//! Design mode, keeps what plays on stage read-only and hands its edits over
//! as one undo step.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::sandbox::{commit_blockers, frozen, locked_widgets, Sandbox};
use klight_engine_core::Engine;
use klight_model::function::{Direction, RunMode};
use klight_model::vc::{ButtonAction, VirtualConsole, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const CHASE: FunctionId = FunctionId(3);
const STEP_A: FunctionId = FunctionId(1);
const STEP_B: FunctionId = FunctionId(2);
const FREE: FunctionId = FunctionId(5);
const PLAYING_BTN: WidgetId = WidgetId(1);
const FREE_BTN: WidgetId = WidgetId(2);

fn internal(id: u64, command: Command) -> CommandEnvelope {
    CommandEnvelope {
        id,
        source: CommandSource::Internal,
        command,
    }
}

fn button(id: WidgetId, function: FunctionId) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Button {
            action: ButtonAction::Toggle,
        },
        props: WidgetProps::default(),
        function: Some(function),
        children: Vec::new(),
    }
}

/// A live in Show mode: a chaser playing two scenes, one more scene that is
/// not playing, and two buttons.
fn live() -> Engine {
    let mut e = engine(test_show());
    let chase = Function {
        id: CHASE,
        folder: None,
        name: "chase".into(),
        kind: FunctionKind::Chaser(Chaser {
            steps: [STEP_A, STEP_B]
                .into_iter()
                .map(|scene| ChaserStep {
                    scene,
                    hold: None,
                    fade: None,
                })
                .collect(),
            hold: TimeValue::Beats(1.0),
            fade: TimeValue::Ms(100),
            direction: Direction::Forward,
            run_mode: RunMode::Loop,
            ..Default::default()
        }),
    };
    for f in [
        scene(1, vec![explicit(fixture(DIM1), intensity(1.0))], 0),
        scene(2, vec![explicit(fixture(DIM2), intensity(1.0))], 0),
        chase,
        scene(
            5,
            vec![explicit(
                fixture(RGB),
                AttributeValue::Color {
                    color: Color::new(1.0, 0.0, 0.0),
                },
            )],
            0,
        ),
    ] {
        ok(&mut e, 0, Command::SetFunction { function: f });
    }
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![button(PLAYING_BTN, CHASE), button(FREE_BTN, FREE)],
            },
        },
    );
    ok(&mut e, 0, Command::StartFunction { id: CHASE });
    ok(
        &mut e,
        0,
        Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        },
    );
    e.tick(0);
    e
}

/// A command only the host sends.
fn host(e: &mut Engine, command: Command) -> Result<CommandOutcome, CommandError> {
    e.apply(0, internal(1, command)).result
}

/// The addresses (1-based) of universe 1 that are lit.
fn lit(e: &Engine) -> Vec<usize> {
    e.frame(U1)
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, v)| **v != 0)
        .map(|(i, _)| i + 1)
        .collect()
}

fn user(sb: &mut Sandbox, live: &Engine, id: u64, command: Command) -> CommandResult {
    sb.apply(
        0,
        &live.runtime_state(),
        CommandEnvelope {
            id,
            source: CommandSource::LocalUi,
            command,
        },
    )
}

fn user_ok(sb: &mut Sandbox, live: &Engine, command: Command) {
    let r = user(sb, live, 1, command.clone());
    assert!(r.result.is_ok(), "{command:?}: {:?}", r.result);
}

fn user_err(sb: &mut Sandbox, live: &Engine, command: Command) -> CommandError {
    user(sb, live, 1, command).result.unwrap_err()
}

fn live_apply(live: &mut Engine, sb: &mut Sandbox, now: u64, command: Command) {
    let env = internal(77, command);
    let r = live.apply(now, env.clone());
    assert!(r.result.is_ok(), "{r:?}");
    sb.mirror(now, &env).unwrap();
}

fn commit(live: &mut Engine, sb: &Sandbox) -> Result<CommandOutcome, CommandError> {
    live.apply(0, internal(99, sb.commit_command())).result
}

#[test]
fn design_mode_cannot_be_entered_while_a_sandbox_is_open() {
    let mut e = live();
    host(&mut e, Command::SetSandboxOpen { open: true }).unwrap();
    let design = Command::SetMode {
        mode: OperatingMode::Design,
        pin: None,
    };
    assert_eq!(err(&mut e, 0, design.clone()), CommandError::SandboxOpen);
    host(&mut e, Command::SetSandboxOpen { open: false }).unwrap();
    ok(&mut e, 0, design);
}

#[test]
fn only_the_host_opens_a_sandbox_or_commits_one() {
    let mut e = live();
    for command in [
        Command::SetSandboxOpen { open: true },
        Command::CommitSandbox {
            commands: Vec::new(),
        },
    ] {
        let r = e
            .apply(
                0,
                CommandEnvelope {
                    id: 1,
                    source: CommandSource::Remote {
                        client: ClientId(1),
                    },
                    command,
                },
            )
            .result;
        assert_eq!(r.unwrap_err(), CommandError::NotPermitted);
    }
}

#[test]
fn the_sandbox_starts_as_the_live_is_and_follows_it() {
    let mut e = live();
    let mut sb = Sandbox::open(&e, 0);
    // The chaser plays in both.
    for t in [0, 100_000] {
        e.tick(t);
        sb.tick(t);
    }
    assert_eq!(lit(sb.engine()), lit(&e));
    assert_eq!(lit(&e), vec![1]);
    // A function the live starts later is started in the sandbox too.
    live_apply(
        &mut e,
        &mut sb,
        200_000,
        Command::StartFunction { id: FREE },
    );
    for t in [200_000, 300_000] {
        e.tick(t);
        sb.tick(t);
    }
    assert!(lit(&e).len() == 2, "{:?}", lit(&e));
    assert_eq!(lit(sb.engine()), lit(&e));
    live_apply(&mut e, &mut sb, 400_000, Command::SetBlackout { on: true });
    for t in [400_000, 500_000] {
        e.tick(t);
        sb.tick(t);
    }
    assert!(lit(&e).is_empty());
    assert!(lit(sb.engine()).is_empty());
}

#[test]
fn what_the_sandbox_does_never_reaches_the_live() {
    let mut e = live();
    let mut sb = Sandbox::open(&e, 0);
    user_ok(
        &mut sb,
        &e,
        Command::SetFunction {
            function: scene(10, vec![explicit(fixture(RGBW), intensity(1.0))], 0),
        },
    );
    user_ok(&mut sb, &e, Command::StartFunction { id: FunctionId(10) });
    user_ok(
        &mut sb,
        &e,
        Command::SetPreview {
            values: vec![explicit(fixture(SPOT1), intensity(1.0))],
            members: vec![fixture(SPOT1)],
        },
    );
    e.tick(50_000);
    sb.tick(50_000);
    assert!(
        lit(sb.engine()).len() > lit(&e).len(),
        "the sandbox shows its work"
    );
    assert_eq!(lit(&e), vec![1], "the stage does not");
    assert!(e.show().function(FunctionId(10)).is_none());
    assert_eq!(e.active_functions(), vec![CHASE]);
}

#[test]
fn what_plays_on_the_live_and_what_it_uses_cannot_be_edited() {
    let e = live();
    let mut sb = Sandbox::open(&e, 0);
    let playing = |what: &CommandError| matches!(what, CommandError::SandboxReadOnly { .. });
    // The chaser and the scenes of its steps cannot be edited or removed.
    for id in [CHASE, STEP_A, STEP_B] {
        let f = e.show().function(id).unwrap().clone();
        assert!(playing(&user_err(
            &mut sb,
            &e,
            Command::SetFunction { function: f }
        )));
        assert!(playing(&user_err(
            &mut sb,
            &e,
            Command::RemoveFunction { id }
        )));
        // Also when picked with others in the FX tree.
        assert!(playing(&user_err(
            &mut sb,
            &e,
            Command::RemoveFunctions {
                ids: vec![FREE, id]
            }
        )));
        assert!(playing(&user_err(
            &mut sb,
            &e,
            Command::MoveFunctions {
                ids: vec![FREE, id],
                folder: None
            }
        )));
    }
    assert!(sb.engine().show().function(FREE).is_some());
    // They can be duplicated; what does not play is free.
    let mut copy = e.show().function(CHASE).unwrap().clone();
    copy.id = FunctionId(30);
    copy.name = "chase copy".into();
    user_ok(&mut sb, &e, Command::SetFunction { function: copy });
    let mut free = e.show().function(FREE).unwrap().clone();
    free.name = "renamed".into();
    user_ok(&mut sb, &e, Command::SetFunction { function: free });
    user_ok(&mut sb, &e, Command::StartFunction { id: FREE });
    user_ok(&mut sb, &e, Command::StopFunction { id: FREE });
}

#[test]
fn the_palettes_and_groups_a_playing_function_uses_are_read_only() {
    let mut e = engine(test_show());
    let palette = Palette {
        id: PaletteId(1),
        name: "warm".into(),
        kind: PaletteKind::Color,
        generic: vec![AttributeValue::Color {
            color: Color::new(1.0, 0.5, 0.0),
        }],
        per_fixture: Vec::new(),
    };
    ok(
        &mut e,
        0,
        Command::SetPalette {
            palette: palette.clone(),
        },
    );
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: scene(
                1,
                vec![
                    SceneValue {
                        target: group(G_DIMMERS),
                        value: ValueSource::Palette { id: PaletteId(1) },
                    },
                    explicit(group(G_DIMMERS), intensity(1.0)),
                ],
                0,
            ),
        },
    );
    ok(&mut e, 0, Command::StartFunction { id: STEP_A });
    ok(
        &mut e,
        0,
        Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        },
    );
    let mut sb = Sandbox::open(&e, 0);
    let mut changed = palette.clone();
    changed.name = "cold".into();
    assert!(matches!(
        user_err(&mut sb, &e, Command::SetPalette { palette: changed }),
        CommandError::SandboxReadOnly { .. }
    ));
    assert!(matches!(
        user_err(&mut sb, &e, Command::RemovePalette { id: PaletteId(1) }),
        CommandError::SandboxReadOnly { .. }
    ));
    assert!(matches!(
        user_err(&mut sb, &e, Command::RemoveGroup { id: G_DIMMERS }),
        CommandError::SandboxReadOnly { .. }
    ));
    // A group nothing playing uses is free.
    user_ok(&mut sb, &e, Command::RemoveGroup { id: G_PIXELS });
}

#[test]
fn the_universes_the_settings_and_the_clock_belong_to_the_live() {
    let e = live();
    let mut sb = Sandbox::open(&e, 0);
    let unavailable = |what: &CommandError| matches!(what, CommandError::SandboxUnavailable { .. });
    for command in [
        Command::RemoveUniverse { id: U1 },
        Command::AddUniverse {
            universe: Universe {
                id: UniverseId(2),
                name: "U2".into(),
                output: None,
            },
        },
        Command::SetShowSettings {
            settings: e.show().settings.clone(),
        },
        Command::SetBpm { bpm: 90.0 },
        Command::TapTempo,
        Command::SetSandboxOpen { open: false },
        Command::LoadShow {
            show: Box::new(Show::new("other")),
        },
    ] {
        let r = user_err(&mut sb, &e, command.clone());
        assert!(unavailable(&r), "{command:?}: {r:?}");
    }
    assert_eq!(sb.log().commands.len(), 0);
}

#[test]
fn console_widgets_bound_to_a_playing_function_work_but_cannot_be_edited() {
    let e = live();
    let mut sb = Sandbox::open(&e, 0);
    let disabled = |what: &CommandError| matches!(what, CommandError::SandboxReadOnly { .. });
    // The core says which ones, for the clients to show.
    let fz = frozen(e.show(), &e.active_functions());
    assert_eq!(locked_widgets(sb.engine().show(), &fz), vec![PLAYING_BTN]);
    // It plays (in the sandbox only).
    user_ok(&mut sb, &e, Command::WidgetPress { id: PLAYING_BTN });
    assert!(disabled(&user_err(
        &mut sb,
        &e,
        Command::MoveWidgets {
            ids: vec![PLAYING_BTN],
            dx: 10,
            dy: 0
        }
    )));
    // A console that drops or changes it is refused; one that keeps it is not.
    let mut console = e.show().virtual_console.clone();
    console.widgets.retain(|w| w.id != PLAYING_BTN);
    assert!(disabled(&user_err(
        &mut sb,
        &e,
        Command::SetVirtualConsole { console }
    )));
    // The widget of a function that does not play works, and can be copied.
    user_ok(&mut sb, &e, Command::WidgetPress { id: FREE_BTN });
    user_ok(&mut sb, &e, Command::WidgetRelease { id: PLAYING_BTN });
    user_ok(
        &mut sb,
        &e,
        Command::MoveWidgets {
            ids: vec![FREE_BTN],
            dx: 10,
            dy: 0,
        },
    );
    user_ok(
        &mut sb,
        &e,
        Command::DuplicateWidgets {
            ids: vec![PLAYING_BTN],
            count: 1,
            dx: 120,
            dy: 0,
            step: Default::default(),
        },
    );
}

fn new_scene(id: u32) -> Command {
    Command::SetFunction {
        function: scene(id, vec![explicit(fixture(RGB), intensity(0.5))], 0),
    }
}

#[test]
fn the_commit_is_one_undo_step_and_returns_the_live_to_how_it_was() {
    let mut e = live();
    let mut sb = Sandbox::open(&e, 0);
    for id in [10, 11, 12] {
        user_ok(&mut sb, &e, new_scene(id));
    }
    user_ok(
        &mut sb,
        &e,
        Command::SetShowName {
            name: "after".into(),
        },
    );
    let before = e.show().clone();
    let depth = e.snapshot().undo_depth;
    commit(&mut e, &sb).unwrap();
    for id in [10, 11, 12] {
        assert!(e.show().function(FunctionId(id)).is_some());
    }
    assert_eq!(e.show().name, "after");
    assert_eq!(e.snapshot().undo_depth, depth + 1, "one step, not four");
    // The live is in Show mode: undo is an edit, the host switches the mode
    // around it; here we only look at the history through the engine.
    host(&mut e, Command::SetSandboxOpen { open: false }).unwrap();
    ok(
        &mut e,
        0,
        Command::SetMode {
            mode: OperatingMode::Design,
            pin: None,
        },
    );
    ok(&mut e, 0, Command::Undo);
    assert_eq!(e.show(), &before);
    ok(&mut e, 0, Command::Redo);
    assert!(e.show().function(FunctionId(12)).is_some());
}

#[test]
fn the_commit_is_all_or_nothing() {
    let mut e = live();
    let before = e.show().clone();
    let depth = e.snapshot().undo_depth;
    let r = e
        .apply(
            0,
            internal(
                1,
                Command::CommitSandbox {
                    commands: vec![
                        new_scene(10),
                        Command::RemoveFunction {
                            id: FunctionId(999),
                        },
                        new_scene(11),
                    ],
                },
            ),
        )
        .result;
    assert!(matches!(r, Err(CommandError::NotFound { .. })), "{r:?}");
    assert_eq!(e.show(), &before, "the first edit was undone with the rest");
    assert_eq!(e.snapshot().undo_depth, depth);
    // Plain edits only: no undo, no loading a show.
    for command in [
        Command::Undo,
        Command::LoadShow {
            show: Box::new(Show::new("x")),
        },
    ] {
        let r = e
            .apply(
                0,
                internal(
                    2,
                    Command::CommitSandbox {
                        commands: vec![command],
                    },
                ),
            )
            .result;
        assert!(matches!(r, Err(CommandError::InvalidValue { .. })), "{r:?}");
    }
    assert_eq!(e.show(), &before);
}

#[test]
fn the_commit_waits_while_a_function_it_changes_runs_on_the_live() {
    let mut e = live();
    let mut sb = Sandbox::open(&e, 0);
    // Free in the sandbox: nothing plays it now.
    let mut edited = e.show().function(FREE).unwrap().clone();
    edited.name = "edited".into();
    user_ok(&mut sb, &e, Command::SetFunction { function: edited });
    // The live starts it meanwhile.
    live_apply(&mut e, &mut sb, 10, Command::StartFunction { id: FREE });
    let err = commit(&mut e, &sb).unwrap_err();
    match err {
        CommandError::SandboxBlocked { functions } => {
            assert_eq!(
                functions,
                vec![e.show().function(FREE).unwrap().name.clone()]
            );
        }
        other => panic!("{other:?}"),
    }
    assert_ne!(e.show().function(FREE).unwrap().name, "edited");
    // Once it stops, the commit goes through.
    live_apply(&mut e, &mut sb, 20, Command::StopFunction { id: FREE });
    e.tick(30);
    commit(&mut e, &sb).unwrap();
    assert_eq!(e.show().function(FREE).unwrap().name, "edited");
}

#[test]
fn a_change_to_what_a_playing_function_uses_blocks_the_commit_and_names_it() {
    let e = live();
    // The scene a playing chaser uses.
    let edit = Command::SetFunction {
        function: scene(1, vec![explicit(fixture(DIM1), intensity(0.1))], 0),
    };
    let blocked = commit_blockers(e.show(), &e.active_functions(), &[edit]);
    assert_eq!(blocked, vec![CHASE]);
    // Nothing a playing function uses: free.
    let free = commit_blockers(e.show(), &e.active_functions(), &[new_scene(10)]);
    assert!(free.is_empty());
    let f = frozen(e.show(), &[CHASE]);
    assert!(f.functions.contains(&STEP_A) && f.functions.contains(&STEP_B));
    assert!(f.fixtures.contains(&DIM1) && f.fixtures.contains(&DIM2));
    assert!(!f.functions.contains(&FREE));
}

#[test]
fn the_sandbox_has_its_own_undo_and_the_log_follows_it() {
    let e = live();
    let mut sb = Sandbox::open(&e, 0);
    user_ok(&mut sb, &e, new_scene(10));
    user_ok(&mut sb, &e, new_scene(11));
    assert_eq!(sb.log().commands.len(), 2);
    user_ok(&mut sb, &e, Command::Undo);
    assert!(sb.engine().show().function(FunctionId(11)).is_none());
    assert_eq!(sb.log().commands, vec![new_scene(10)]);
    user_ok(&mut sb, &e, Command::Redo);
    assert_eq!(sb.log().commands, vec![new_scene(10), new_scene(11)]);
    // A new edit after an undo drops what could have been redone.
    user_ok(&mut sb, &e, Command::Undo);
    user_ok(&mut sb, &e, new_scene(12));
    assert_eq!(sb.log().commands, vec![new_scene(10), new_scene(12)]);
    assert_eq!(
        user_err(&mut sb, &e, Command::Redo),
        CommandError::NothingToUndo
    );
    // The live has none of it, and the sandbox cannot undo what is the live's.
    assert!(e.show().function(FunctionId(10)).is_none());
    user_ok(&mut sb, &e, Command::Undo);
    user_ok(&mut sb, &e, Command::Undo);
    assert_eq!(
        user_err(&mut sb, &e, Command::Undo),
        CommandError::NothingToUndo
    );
    assert!(sb.log().commands.is_empty());
}

#[test]
fn what_is_stored_from_the_programmer_is_logged_as_what_it_made() {
    let mut e = live();
    let mut sb = Sandbox::open(&e, 0);
    user_ok(
        &mut sb,
        &e,
        Command::ProgrammerSet {
            target: fixture(RGB),
            value: intensity(0.7),
        },
    );
    user_ok(
        &mut sb,
        &e,
        Command::StoreProgrammerAsScene {
            id: None,
            name: "from programmer".into(),
        },
    );
    let log = sb.log();
    assert_eq!(log.commands.len(), 1);
    assert!(
        matches!(&log.commands[0], Command::SetFunction { function } if function.name == "from programmer"),
        "{:?}",
        log.commands
    );
    // The live has no such programmer; the commit still makes the same scene.
    commit(&mut e, &sb).unwrap();
    assert_eq!(
        e.show()
            .functions
            .iter()
            .find(|f| f.name == "from programmer"),
        sb.engine()
            .show()
            .functions
            .iter()
            .find(|f| f.name == "from programmer")
    );
}

#[test]
fn a_saved_log_reopens_the_sandbox_and_a_stale_one_is_refused() {
    let e = live();
    let mut sb = Sandbox::open(&e, 0);
    user_ok(&mut sb, &e, new_scene(10));
    user_ok(&mut sb, &e, new_scene(11));
    let log = sb.log();
    let json = serde_json::to_string(&log).unwrap();
    let log: SandboxLog = serde_json::from_str(&json).unwrap();
    let again = Sandbox::reopen(&e, 0, &log).ok().unwrap();
    assert_eq!(again.engine().show(), sb.engine().show());
    assert_eq!(again.log(), log);
    // A log that no longer fits: a function of the live now plays what the
    // log would change (here, the log meets another live).
    let other = engine(test_show());
    let stale = SandboxLog {
        commands: vec![
            new_scene(10),
            Command::RemoveFunction {
                id: FunctionId(404),
            },
        ],
    };
    let (at, _) = Sandbox::reopen(&other, 0, &stale).err().unwrap();
    assert_eq!(at, 1);
}

#[test]
fn the_sandbox_switches_between_editing_and_testing_without_touching_the_live() {
    let e = live();
    let mut sb = Sandbox::open(&e, 0);
    user_ok(&mut sb, &e, new_scene(10));
    // Testing: Show mode, where edits are locked, as on the live.
    user_ok(
        &mut sb,
        &e,
        Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        },
    );
    assert_eq!(
        user_err(&mut sb, &e, new_scene(11)),
        CommandError::ShowModeLocked
    );
    user_ok(&mut sb, &e, Command::StartFunction { id: FunctionId(10) });
    user_ok(
        &mut sb,
        &e,
        Command::SetMode {
            mode: OperatingMode::Design,
            pin: None,
        },
    );
    user_ok(&mut sb, &e, new_scene(11));
    assert_eq!(sb.log().commands, vec![new_scene(10), new_scene(11)]);
    assert_eq!(e.snapshot().state.mode, OperatingMode::Show);
}

// ---- review of PR #47: the commit touches the live runtime once, and only
// ---- when it can go through.

fn channel_fader(id: WidgetId, fixture: FixtureId) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Slider {
            mode: klight_model::vc::SliderMode::Channel,
        },
        props: WidgetProps {
            channel: Some(klight_model::vc::ChannelBinding::FixtureChannel {
                fixture,
                channel: 0,
            }),
            ..WidgetProps::default()
        },
        function: None,
        children: Vec::new(),
    }
}

fn console_command(widgets: Vec<Widget>) -> Command {
    Command::SetVirtualConsole {
        console: VirtualConsole { widgets },
    }
}

#[test]
fn a_full_undo_history_keeps_the_commit_as_one_step() {
    let mut e = Engine::new(
        test_show(),
        klight_engine_core::EngineConfig {
            undo_limit: 3,
            ..Default::default()
        },
    );
    host(&mut e, Command::SetSandboxOpen { open: true }).unwrap();
    // Fill the history: three commits of one scene each.
    for id in [10, 11, 12] {
        let r = e.apply(
            0,
            internal(
                1,
                Command::CommitSandbox {
                    commands: vec![new_scene(id)],
                },
            ),
        );
        r.result.unwrap();
    }
    let after_three = e.show().clone();
    e.apply(
        0,
        internal(
            2,
            Command::CommitSandbox {
                commands: vec![new_scene(20), new_scene(21), new_scene(22)],
            },
        ),
    )
    .result
    .unwrap();
    host(&mut e, Command::SetSandboxOpen { open: false }).unwrap();
    ok(
        &mut e,
        0,
        Command::SetMode {
            mode: OperatingMode::Design,
            pin: None,
        },
    );
    // The first undo takes back the whole commit...
    ok(&mut e, 0, Command::Undo);
    assert_eq!(e.show(), &after_three);
    // ...and the second goes to the state before the last of the others,
    // never to the middle of the commit.
    ok(&mut e, 0, Command::Undo);
    for id in [20, 21, 22] {
        assert!(e.show().function(FunctionId(id)).is_none());
    }
    assert!(e.show().function(FunctionId(12)).is_none());
    assert!(e.show().function(FunctionId(11)).is_some());
}

#[test]
fn a_changed_fader_that_holds_channels_on_the_live_blocks_the_commit() {
    let mut e = live();
    const FADER: WidgetId = WidgetId(30);
    ok_design(&mut e, |e| {
        let mut widgets = e.show().virtual_console.widgets.clone();
        widgets.push(channel_fader(FADER, DIM1));
        ok(e, 0, console_command(widgets));
    });
    // The operator holds channels with it on the live.
    ok(
        &mut e,
        1,
        Command::WidgetSetValue {
            id: FADER,
            value: 0.7,
        },
    );
    e.tick(2);
    let held = e.snapshot().state.channels;
    assert!(!held.is_empty(), "the fader holds channels");
    let before = e.show().clone();
    let depth = e.snapshot().undo_depth;

    // In the sandbox its target changes: at the commit the live would let go
    // of the channels it holds, on stage.
    let mut sb = Sandbox::open(&e, 0);
    let mut widgets = sb.engine().show().virtual_console.widgets.clone();
    for w in &mut widgets {
        if w.id == FADER {
            *w = channel_fader(FADER, DIM2);
        }
    }
    user_ok(&mut sb, &e, console_command(widgets));
    let err = commit(&mut e, &sb).unwrap_err();
    assert!(
        matches!(&err, CommandError::SandboxBlocked { functions } if functions.iter().any(|f| f.contains("30"))),
        "{err:?}"
    );
    assert_eq!(e.show(), &before);
    assert_eq!(e.snapshot().undo_depth, depth);
    e.tick(3);
    assert_eq!(
        e.snapshot().state.channels,
        held,
        "the stage did not change"
    );
}

#[test]
fn a_widget_bound_to_a_function_that_plays_cannot_vanish_at_the_commit() {
    let mut e = live();
    let mut sb = Sandbox::open(&e, 0);
    // The sandbox drops the whole console, button of the playing chaser included:
    // the sandbox itself refuses that (the widget is disabled there), so the
    // commit is handed a log the sandbox would not have made.
    let before = e.show().clone();
    let err = e
        .apply(
            0,
            internal(
                9,
                Command::CommitSandbox {
                    commands: vec![console_command(vec![button(FREE_BTN, FREE)])],
                },
            ),
        )
        .result
        .unwrap_err();
    assert!(
        matches!(err, CommandError::SandboxBlocked { .. }),
        "{err:?}"
    );
    assert_eq!(e.show(), &before);
    // The sandbox's own check says the same on its side.
    let r = user(
        &mut sb,
        &e,
        1,
        console_command(vec![button(FREE_BTN, FREE)]),
    );
    assert!(r.result.is_err());
}

#[test]
fn a_refused_commit_leaves_the_runtime_as_it_was() {
    let mut e = live();
    const FADER: WidgetId = WidgetId(30);
    ok_design(&mut e, |e| {
        let mut widgets = e.show().virtual_console.widgets.clone();
        widgets.push(channel_fader(FADER, DIM1));
        ok(e, 0, console_command(widgets));
    });
    ok(
        &mut e,
        1,
        Command::WidgetSetValue {
            id: FADER,
            value: 0.7,
        },
    );
    e.tick(2);
    let held = e.snapshot().state.channels;
    let depth = e.snapshot().undo_depth;
    // The first edit would move the fader's channels; the second is refused.
    let mut widgets = e.show().virtual_console.widgets.clone();
    for w in &mut widgets {
        if w.id == FADER {
            *w = channel_fader(FADER, DIM2);
        }
    }
    let r = e
        .apply(
            3,
            internal(
                3,
                Command::CommitSandbox {
                    commands: vec![
                        console_command(widgets),
                        Command::RemoveFunction {
                            id: FunctionId(999),
                        },
                    ],
                },
            ),
        )
        .result;
    assert!(matches!(r, Err(CommandError::NotFound { .. })), "{r:?}");
    e.tick(4);
    assert_eq!(e.snapshot().state.channels, held);
    assert_eq!(e.snapshot().undo_depth, depth);
}

#[test]
fn a_large_commit_is_cheap_on_the_live_tick() {
    let mut e = live();
    // A show of some size: the cost of each command used to grow with it.
    let base: Vec<Command> = (0..600u32)
        .map(|i| Command::SetFunction {
            function: scene(2000 + i, vec![explicit(fixture(DIM1), intensity(0.5))], 0),
        })
        .collect();
    e.apply(0, internal(1, Command::CommitSandbox { commands: base }))
        .result
        .unwrap();
    let commands: Vec<Command> = (0..1000u32)
        .map(|i| Command::SetFunction {
            function: scene(
                500 + i % 200,
                vec![explicit(
                    fixture(DIM1),
                    intensity(f32::from(u16::try_from(i % 100).unwrap()) / 100.0),
                )],
                0,
            ),
        })
        .collect();
    let depth = e.snapshot().undo_depth;
    let started = std::time::Instant::now();
    e.apply(0, internal(1, Command::CommitSandbox { commands }))
        .result
        .unwrap();
    // One recompile, not one per command: well within a few ticks' budget.
    assert!(
        started.elapsed() < std::time::Duration::from_millis(50),
        "the commit took {:?}",
        started.elapsed()
    );
    assert_eq!(e.snapshot().undo_depth, depth + 1);
}

#[test]
fn an_undo_takes_back_everything_one_step_made_and_a_step_that_stored_nothing() {
    let e = live();
    let mut sb = Sandbox::open(&e, 0);
    user_ok(&mut sb, &e, new_scene(10));
    // Programmer with a value, stored twice as the same scene: the second
    // store makes an engine undo step with nothing new in the log.
    user_ok(
        &mut sb,
        &e,
        Command::ProgrammerSet {
            target: fixture(DIM1),
            value: intensity(0.5),
        },
    );
    user_ok(
        &mut sb,
        &e,
        Command::StoreProgrammerAsScene {
            id: Some(FunctionId(11)),
            name: "stored".into(),
        },
    );
    user_ok(
        &mut sb,
        &e,
        Command::StoreProgrammerAsScene {
            id: Some(FunctionId(11)),
            name: "stored".into(),
        },
    );
    // The last store left no entry: undoing it must not take back the first.
    user_ok(&mut sb, &e, Command::Undo);
    assert!(sb.engine().show().function(FunctionId(11)).is_some());
    assert!(sb
        .log()
        .commands
        .iter()
        .any(|c| matches!(c, Command::SetFunction { function } if function.id == FunctionId(11))));
    user_ok(&mut sb, &e, Command::Undo);
    assert!(sb.engine().show().function(FunctionId(11)).is_none());
    assert_eq!(sb.log().commands, vec![new_scene(10)]);
}

#[test]
fn a_command_the_live_took_and_the_sandbox_refuses_is_reported() {
    let e = live();
    let mut sb = Sandbox::open(&e, 0);
    // Starting a function that does not exist in the sandbox.
    let env = internal(
        5,
        Command::StartFunction {
            id: FunctionId(404),
        },
    );
    assert!(sb.mirror(0, &env).is_err());
}

/// Runs `f` with the live in Design mode, then back in Show mode.
fn ok_design(e: &mut Engine, f: impl FnOnce(&mut Engine)) {
    ok(
        e,
        0,
        Command::SetMode {
            mode: OperatingMode::Design,
            pin: None,
        },
    );
    f(e);
    ok(
        e,
        0,
        Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        },
    );
}

// ---- playing what the live plays (SPEC §8.5: *Running what the live plays*,
// ---- *Detached*, *Fixtures in the sandbox*).

const DIMMER_ON: FunctionId = FunctionId(10);
const FADER: WidgetId = WidgetId(40);

fn playback_fader(id: WidgetId, function: FunctionId) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Slider {
            mode: klight_model::vc::SliderMode::Playback,
        },
        props: WidgetProps::default(),
        function: Some(function),
        children: Vec::new(),
    }
}

/// A live in Show mode with one widget, `fader`, and the scene `Dimmer On`
/// (Dim 2 at full).
fn live_with(fader: Widget) -> Engine {
    let mut e = engine(test_show());
    ok(
        &mut e,
        0,
        Command::SetFunction {
            function: scene(10, vec![explicit(fixture(DIM2), intensity(1.0))], 0),
        },
    );
    ok(&mut e, 0, console_command(vec![fader]));
    ok(
        &mut e,
        0,
        Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        },
    );
    e
}

fn tick_both(e: &mut Engine, sb: &mut Sandbox, t: u64) {
    e.tick(t);
    sb.tick(t);
}

#[test]
fn a_fader_of_the_live_is_pulled_down_in_the_sandbox_only_until_it_follows_the_live_again() {
    // The operator's case: Dimmer On at full from a playback fader on the live.
    let mut e = live_with(playback_fader(FADER, DIMMER_ON));
    ok(
        &mut e,
        0,
        Command::WidgetSetValue {
            id: FADER,
            value: 1.0,
        },
    );
    e.tick(1);
    assert_eq!(dmx(&e, 2), 255);
    let mut sb = Sandbox::open(&e, 1);

    // In the sandbox the fader of a function the live plays works.
    user_ok(
        &mut sb,
        &e,
        Command::WidgetSetValue {
            id: FADER,
            value: 0.0,
        },
    );
    tick_both(&mut e, &mut sb, 10_000);
    assert_eq!(dmx(sb.engine(), 2), 0, "the sandbox is dark");
    assert_eq!(dmx(&e, 2), 255, "the stage is not");
    assert!(sb.detached().functions.contains(&DIMMER_ON));

    // The live moves it (a controller would too): the sandbox stays as the
    // user left it.
    live_apply(
        &mut e,
        &mut sb,
        20_000,
        Command::WidgetSetValue {
            id: FADER,
            value: 0.5,
        },
    );
    tick_both(&mut e, &mut sb, 30_000);
    assert_eq!(dmx(&e, 2), 128);
    assert_eq!(dmx(sb.engine(), 2), 0);

    // Follow live: the live state at once, then the live again.
    user_ok(
        &mut sb,
        &e,
        Command::SandboxFollowLive {
            item: Some(SandboxItem::Function { id: DIMMER_ON }),
        },
    );
    tick_both(&mut e, &mut sb, 40_000);
    assert_eq!(dmx(sb.engine(), 2), 128);
    assert!(sb.detached().is_empty());
    live_apply(
        &mut e,
        &mut sb,
        50_000,
        Command::WidgetSetValue {
            id: FADER,
            value: 0.2,
        },
    );
    tick_both(&mut e, &mut sb, 60_000);
    assert_eq!(dmx(sb.engine(), 2), dmx(&e, 2));
    assert_eq!(dmx(&e, 2), 51);
}

#[test]
fn stop_all_in_the_sandbox_stops_nothing_on_the_live_and_stop_all_of_the_live_spares_what_is_detached(
) {
    let mut e = live();
    let mut sb = Sandbox::open(&e, 0);
    user_ok(&mut sb, &e, Command::StopAll);
    tick_both(&mut e, &mut sb, 200_000);
    assert!(lit(sb.engine()).is_empty());
    assert_eq!(lit(&e), vec![1], "the stage plays on");
    assert!(sb.detached().functions.contains(&CHASE));

    // The chaser follows the live again; a function the user starts does not.
    user_ok(&mut sb, &e, Command::SandboxFollowLive { item: None });
    user_ok(&mut sb, &e, Command::StartFunction { id: FREE });
    assert_eq!(sb.engine().active_functions(), vec![CHASE, FREE]);
    live_apply(&mut e, &mut sb, 300_000, Command::StopAll);
    tick_both(&mut e, &mut sb, 400_000);
    assert!(e.active_functions().is_empty());
    assert_eq!(sb.engine().active_functions(), vec![FREE]);
}

#[test]
fn a_channel_fader_released_in_the_sandbox_is_detached_until_it_follows_the_live() {
    let mut e = live_with(channel_fader(FADER, DIM2));
    ok(
        &mut e,
        0,
        Command::WidgetSetValue {
            id: FADER,
            value: 1.0,
        },
    );
    e.tick(1);
    let mut sb = Sandbox::open(&e, 1);
    user_ok(
        &mut sb,
        &e,
        Command::ReleaseWidgetChannels { widget: FADER },
    );
    tick_both(&mut e, &mut sb, 10_000);
    assert_eq!((dmx(sb.engine(), 2), dmx(&e, 2)), (0, 255));
    assert!(sb.detached().faders.contains(&FADER));

    // Releases and moves of the live leave it alone.
    live_apply(
        &mut e,
        &mut sb,
        20_000,
        Command::WidgetSetValue {
            id: FADER,
            value: 0.5,
        },
    );
    live_apply(&mut e, &mut sb, 20_000, Command::ProgrammerClear);
    live_apply(
        &mut e,
        &mut sb,
        20_000,
        Command::WidgetSetValue {
            id: FADER,
            value: 0.5,
        },
    );
    tick_both(&mut e, &mut sb, 30_000);
    assert_eq!((dmx(sb.engine(), 2), dmx(&e, 2)), (0, 128));

    user_ok(&mut sb, &e, Command::SandboxFollowLive { item: None });
    tick_both(&mut e, &mut sb, 40_000);
    assert_eq!(dmx(sb.engine(), 2), 128);
    let taken = |x: &Engine| x.snapshot().state.faders.first().map(|f| f.taken);
    assert_eq!(taken(sb.engine()), Some(true));
}

#[test]
fn what_the_sandbox_played_never_reaches_the_live_at_the_commit() {
    let mut e = live_with(playback_fader(FADER, DIMMER_ON));
    ok(
        &mut e,
        0,
        Command::WidgetSetValue {
            id: FADER,
            value: 1.0,
        },
    );
    e.tick(1);
    let before = e.runtime_state();
    let mut sb = Sandbox::open(&e, 1);
    user_ok(
        &mut sb,
        &e,
        Command::WidgetSetValue {
            id: FADER,
            value: 0.0,
        },
    );
    user_ok(&mut sb, &e, Command::StopAll);
    user_ok(&mut sb, &e, new_scene(20));
    user_ok(&mut sb, &e, Command::StartFunction { id: FunctionId(20) });
    // Only the edit travels.
    assert_eq!(sb.log().commands.len(), 1);
    commit(&mut e, &sb).unwrap();
    e.tick(2);
    let after = e.runtime_state();
    assert_eq!(after.active, before.active);
    assert_eq!(after.faders, before.faders);
    assert_eq!(dmx(&e, 2), 255);
    assert!(e.show().function(FunctionId(20)).is_some());
}

fn patched(e: &Engine, id: FixtureId) -> PatchedFixture {
    e.show().fixture(id).unwrap().clone()
}

#[test]
fn new_fixtures_are_patched_in_the_sandbox_and_committed() {
    let mut e = live();
    let mut sb = Sandbox::open(&e, 0);
    let mut new = patched(&e, DIM1);
    new.id = FixtureId(20);
    new.name = "Dim new".into();
    new.address = 300;
    user_ok(
        &mut sb,
        &e,
        Command::PatchFixture {
            fixture: new,
            force: false,
        },
    );
    // What is made for it in the same commit is checked against it.
    user_ok(
        &mut sb,
        &e,
        Command::SetFunction {
            function: scene(
                21,
                vec![explicit(fixture(FixtureId(20)), intensity(1.0))],
                0,
            ),
        },
    );
    let mut widgets = sb.engine().show().virtual_console.widgets.clone();
    widgets.push(channel_fader(WidgetId(41), FixtureId(20)));
    user_ok(&mut sb, &e, console_command(widgets));
    user_ok(&mut sb, &e, Command::StartFunction { id: FunctionId(21) });
    tick_both(&mut e, &mut sb, 10_000);
    assert_eq!(dmx(sb.engine(), 300), 255);
    assert_eq!(dmx(&e, 300), 0);
    commit(&mut e, &sb).unwrap();
    assert!(e.show().fixture(FixtureId(20)).is_some());
    assert!(e.show().virtual_console.find(WidgetId(41)).is_some());
    e.tick(20_000);
    assert_eq!(dmx(&e, 300), 0, "the commit starts nothing");
}

#[test]
fn a_fixture_is_unpatched_or_moved_only_while_nothing_on_the_live_is_related_to_it() {
    let mut e = live();
    let mut sb = Sandbox::open(&e, 0);
    let read_only = |what: &CommandError| matches!(what, CommandError::SandboxReadOnly { .. });
    // The chaser playing on the live uses Dim 1.
    assert!(read_only(&user_err(
        &mut sb,
        &e,
        Command::UnpatchFixture { id: DIM1 }
    )));
    // The patch grid follows the same rule: a fixture the live uses stays
    // where it is, a free one moves.
    let to = |fixture, address| Command::ReaddressFixtures {
        moves: vec![klight_model::readdress::AddressMove { fixture, address }],
    };
    assert!(read_only(&user_err(&mut sb, &e, to(DIM1, 400))));
    user_ok(&mut sb, &e, to(RGBW, 400));
    assert_eq!(sb.engine().show().fixture(RGBW).unwrap().address, 400);
    user_ok(&mut sb, &e, Command::Undo);
    // Ticked together with free ones, it stays with the error it gives
    // alone, as a warning; the free ones go.
    let alone = user_err(&mut sb, &e, Command::UnpatchFixture { id: DIM1 }).to_string();
    assert_eq!(
        user_err(&mut sb, &e, Command::UnpatchFixtures { ids: vec![DIM1] }).to_string(),
        alone
    );
    let r = user(
        &mut sb,
        &e,
        7,
        Command::UnpatchFixtures {
            ids: vec![SPOT1, DIM1, SPOT2],
        },
    );
    assert_eq!(r.result.unwrap().warnings, vec![alone]);
    assert!(sb.engine().show().fixture(SPOT1).is_none());
    assert!(sb.engine().show().fixture(SPOT2).is_none());
    assert!(sb.engine().show().fixture(DIM1).is_some());
    // One undo step brings the free ones back.
    user_ok(&mut sb, &e, Command::Undo);
    assert!(sb.engine().show().fixture(SPOT1).is_some());
    let mut moved = patched(&e, DIM1);
    moved.address = 400;
    assert!(read_only(&user_err(
        &mut sb,
        &e,
        Command::PatchFixture {
            fixture: moved,
            force: false
        }
    )));
    // A raw channel held on the live counts, where a fixture is and where it
    // would go.
    live_apply(
        &mut e,
        &mut sb,
        0,
        Command::SetChannel {
            universe: U1,
            address: 300,
            value: Some(10),
        },
    );
    let mut onto_held = patched(&e, RGB);
    onto_held.address = 299;
    assert!(read_only(&user_err(
        &mut sb,
        &e,
        Command::PatchFixture {
            fixture: onto_held,
            force: false
        }
    )));
    // Moved on the patch grid, a fixture takes the footprint the sandbox gave
    // it: as a 12-channel bar, RGBW at 290 reaches the held channel 300.
    let bigger = as_bar(&e, RGBW);
    user_ok(
        &mut sb,
        &e,
        Command::PatchFixture {
            fixture: bigger,
            force: false,
        },
    );
    assert!(read_only(&user_err(&mut sb, &e, to(RGBW, 290))));
    user_ok(&mut sb, &e, Command::Undo);
    // Nothing on the live is related to these.
    let mut rgbw = patched(&e, RGBW);
    rgbw.address = 200;
    user_ok(
        &mut sb,
        &e,
        Command::PatchFixture {
            fixture: rgbw,
            force: false,
        },
    );
    user_ok(&mut sb, &e, Command::UnpatchFixture { id: SPOT1 });
    commit(&mut e, &sb).unwrap();
    assert_eq!(e.show().fixture(RGBW).unwrap().address, 200);
    assert!(e.show().fixture(SPOT1).is_none());
}

/// `id` re-patched as a 12-channel Pixel Bar, where it is.
fn as_bar(e: &Engine, id: FixtureId) -> PatchedFixture {
    let mut f = patched(e, id);
    f.definition = patched(e, BAR).definition;
    f.mode = "12 Channel".into();
    f
}

#[test]
fn a_fixture_moved_on_the_patch_grid_is_checked_where_it_lands_at_the_commit() {
    let mut e = live();
    let mut sb = Sandbox::open(&e, 0);
    user_ok(
        &mut sb,
        &e,
        Command::PatchFixture {
            fixture: as_bar(&e, RGBW),
            force: false,
        },
    );
    user_ok(
        &mut sb,
        &e,
        Command::ReaddressFixtures {
            moves: vec![klight_model::readdress::AddressMove {
                fixture: RGBW,
                address: 290,
            }],
        },
    );
    // Since then the live holds channel 300, which the bar at 290 reaches.
    live_apply(
        &mut e,
        &mut sb,
        0,
        Command::SetChannel {
            universe: U1,
            address: 300,
            value: Some(10),
        },
    );
    let err = commit(&mut e, &sb).unwrap_err();
    assert!(
        matches!(&err, CommandError::SandboxBlocked { functions } if functions.iter().any(|f| f.contains("1.300"))),
        "{err:?}"
    );
    assert_eq!(e.show().fixture(RGBW).unwrap().address, 20);
}

#[test]
fn a_commit_is_refused_when_the_live_started_using_a_fixture_it_changes() {
    let mut e = live();
    let mut sb = Sandbox::open(&e, 0);
    // The scene FREE uses RGB: it does not play yet.
    user_ok(&mut sb, &e, Command::UnpatchFixture { id: RGB });
    let mut new = patched(&e, DIM1);
    new.id = FixtureId(20);
    new.address = 300;
    user_ok(
        &mut sb,
        &e,
        Command::PatchFixture {
            fixture: new,
            force: false,
        },
    );
    live_apply(&mut e, &mut sb, 0, Command::StartFunction { id: FREE });
    live_apply(
        &mut e,
        &mut sb,
        0,
        Command::SetChannel {
            universe: U1,
            address: 300,
            value: Some(10),
        },
    );
    let before = e.show().clone();
    let err = commit(&mut e, &sb).unwrap_err();
    let CommandError::SandboxBlocked { functions } = &err else {
        panic!("{err:?}");
    };
    assert!(functions.iter().any(|f| f.contains("RGB")), "{functions:?}");
    assert!(functions.iter().any(|f| f.contains("300")), "{functions:?}");
    assert_eq!(e.show(), &before);
}

#[test]
fn what_the_live_does_with_something_deleted_in_the_sandbox_is_not_a_divergence() {
    let mut e = live();
    let mut sb = Sandbox::open(&e, 0);
    user_ok(&mut sb, &e, Command::RemoveFunction { id: FREE });
    user_ok(
        &mut sb,
        &e,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![button(PLAYING_BTN, CHASE)],
            },
        },
    );
    // The live uses them: the sandbox, which has them no more, leaves it out.
    live_apply(&mut e, &mut sb, 0, Command::StartFunction { id: FREE });
    live_apply(&mut e, &mut sb, 0, Command::WidgetPress { id: FREE_BTN });
    assert!(sb.engine().show().function(FREE).is_none());
}

#[test]
fn a_commit_waits_for_what_plays_among_several_deleted_or_moved_functions() {
    for command in [
        Command::RemoveFunctions { ids: vec![FREE] },
        Command::MoveFunctions {
            ids: vec![FREE],
            folder: None,
        },
    ] {
        let mut e = live();
        let mut sb = Sandbox::open(&e, 0);
        user_ok(&mut sb, &e, command);
        host(&mut e, Command::StartFunction { id: FREE }).unwrap();
        assert!(matches!(
            commit(&mut e, &sb),
            Err(CommandError::SandboxBlocked { .. })
        ));
    }
}

#[test]
fn a_restart_keeps_the_edits_of_what_the_live_started_since() {
    let mut e = live();
    let mut sb = Sandbox::open(&e, 0);
    user_ok(&mut sb, &e, Command::RemoveFunction { id: FREE });
    let log = sb.log();
    // The live starts it: a new copy must not drop the edit made before.
    host(&mut e, Command::StartFunction { id: FREE }).unwrap();
    let mut again = Sandbox::open(&e, 0);
    again.replay_accepted(0, &log).unwrap();
    assert_eq!(again.log(), log);
    // The commit is what waits for it to stop.
    assert!(matches!(
        commit(&mut e, &again),
        Err(CommandError::SandboxBlocked { .. })
    ));
}

// ---- animation widgets with movement patterns (SPEC §7.6, §8.5)

const PAT_A: FunctionId = FunctionId(60);
const PAT_B: FunctionId = FunctionId(61);
const PATTERNS: WidgetId = WidgetId(62);

fn pattern_movement(id: FunctionId) -> Function {
    Function {
        id,
        folder: None,
        name: format!("m{}", id.0),
        kind: FunctionKind::MovementEffect(MovementEffect {
            group: G_SPOTS,
            shape: klight_model::function::MovementShape::Circle,
            center_pan: 0.0,
            center_tilt: 0.0,
            width: 60.0,
            height: 20.0,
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
    }
}

fn animation_widget(patterns: Vec<FunctionId>) -> Widget {
    Widget {
        id: PATTERNS,
        kind: WidgetKind::Animation,
        props: WidgetProps {
            patterns,
            ..WidgetProps::default()
        },
        function: Some(PAT_A),
        children: Vec::new(),
    }
}

fn live_with_patterns() -> Engine {
    let mut e = live();
    ok_design(&mut e, |e| {
        for f in [pattern_movement(PAT_A), pattern_movement(PAT_B)] {
            ok(e, 0, Command::SetFunction { function: f });
        }
        ok(
            e,
            0,
            Command::SetVirtualConsole {
                console: VirtualConsole {
                    widgets: vec![animation_widget(vec![PAT_B])],
                },
            },
        );
    });
    e
}

fn centers(e: &Engine) -> Vec<(FunctionId, Option<f32>)> {
    let mut v: Vec<_> = e
        .runtime_state()
        .effect_overrides
        .iter()
        .map(|o| (o.function, o.center_pan))
        .collect();
    v.sort_by_key(|(f, _)| f.0);
    v
}

#[test]
fn the_frame_of_the_live_does_not_overwrite_what_the_sandbox_shaped() {
    let mut e = live_with_patterns();
    let mut sb = Sandbox::open(&e, 1);
    let frame = |v: f32| Command::SetAnimationFrame {
        widget: PATTERNS,
        value: EffectOverride::CenterPan(v),
    };
    // In the sandbox pattern A plays and is shaped: it is detached.
    user_ok(
        &mut sb,
        &e,
        Command::SelectAnimationPattern {
            widget: PATTERNS,
            function: PAT_A,
        },
    );
    user_ok(&mut sb, &e, frame(5.0));
    assert!(sb.detached().functions.contains(&PAT_A));
    // The live operator drags the pad of the same widget.
    live_apply(&mut e, &mut sb, 10_000, frame(50.0));
    assert_eq!(centers(&e), vec![(PAT_A, Some(50.0)), (PAT_B, Some(50.0))]);
    assert_eq!(
        centers(sb.engine()),
        vec![(PAT_A, Some(5.0)), (PAT_B, Some(50.0))],
        "the detached pattern keeps what the user left; the other follows the live"
    );
}

#[test]
fn a_widget_with_a_pattern_that_plays_on_the_live_is_locked_and_keeps_its_patterns() {
    let mut e = live_with_patterns();
    ok_design(&mut e, |e| {
        ok(e, 0, Command::StartFunction { id: PAT_B });
    });
    let show = e.show().clone();
    let locked = locked_widgets(&show, &frozen(&show, &[PAT_B]));
    assert_eq!(locked, vec![PATTERNS]);
    // Taking the playing pattern off the widget would leave the live without
    // the control of what plays: the commit is blocked.
    let mut sb = Sandbox::open(&e, 1);
    let mut edited = show.virtual_console.clone();
    edited.widgets = vec![animation_widget(vec![])];
    let r = user(
        &mut sb,
        &e,
        1,
        Command::SetVirtualConsole { console: edited },
    );
    if r.result.is_ok() {
        assert!(commit(&mut e, &sb).is_err());
    }
}

#[test]
fn the_live_using_an_animation_widget_deleted_in_the_sandbox_is_left_out() {
    // Regression: the sandbox refused the live's pattern button and pad on a
    // widget its user deleted, and was started again at every use.
    let mut e = live_with_patterns();
    let mut sb = Sandbox::open(&e, 1);
    user_ok(
        &mut sb,
        &e,
        Command::SetVirtualConsole {
            console: VirtualConsole { widgets: vec![] },
        },
    );
    live_apply(
        &mut e,
        &mut sb,
        10_000,
        Command::SelectAnimationPattern {
            widget: PATTERNS,
            function: PAT_B,
        },
    );
    live_apply(
        &mut e,
        &mut sb,
        20_000,
        Command::SetAnimationFrame {
            widget: PATTERNS,
            value: EffectOverride::CenterPan(30.0),
        },
    );
}

#[test]
fn a_live_pattern_press_on_a_detached_pattern_still_stops_the_others_here() {
    // Regression: the sandbox left out the whole press, so a pattern the user
    // never touched kept playing here after the live stopped it.
    let mut e = live_with_patterns();
    let mut sb = Sandbox::open(&e, 1);
    let press = |function| Command::SelectAnimationPattern {
        widget: PATTERNS,
        function,
    };
    live_apply(&mut e, &mut sb, 10_000, press(PAT_B));
    // The user starts A from elsewhere: A is detached, B is not.
    user_ok(&mut sb, &e, Command::StartFunction { id: PAT_A });
    assert!(sb.detached().functions.contains(&PAT_A));
    assert!(!sb.detached().functions.contains(&PAT_B));
    // The live operator presses A: the live stops B and plays A.
    live_apply(&mut e, &mut sb, 20_000, press(PAT_A));
    let playing = |e: &Engine| -> Vec<FunctionId> {
        e.runtime_state()
            .active
            .iter()
            .map(|a| a.id)
            .filter(|id| [PAT_A, PAT_B].contains(id))
            .collect()
    };
    assert_eq!(playing(&e), vec![PAT_A]);
    assert_eq!(
        playing(sb.engine()),
        vec![PAT_A],
        "B follows the live; A keeps what the user left"
    );
}

#[test]
fn an_animation_widget_acts_on_every_pattern_in_the_sandbox() {
    // Regression: only the bound function marked the widget detached and was
    // given back by Follow live, not a pattern the user played.
    let e = live_with_patterns();
    let show = e.show().clone();
    let w = show.virtual_console.find(PATTERNS).unwrap();
    let items = klight_engine_core::sandbox::widget_items(&show, w);
    assert_eq!(
        items,
        vec![
            SandboxItem::Function { id: PAT_A },
            SandboxItem::Function { id: PAT_B }
        ]
    );
    let other = button(FREE_BTN, FREE);
    assert_eq!(
        klight_engine_core::sandbox::widget_items(&show, &other),
        klight_engine_core::sandbox::widget_item(&other)
            .into_iter()
            .collect::<Vec<_>>()
    );
}
