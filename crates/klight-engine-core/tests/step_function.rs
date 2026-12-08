//! `StepFunction`, what the step buttons of the cue list widget send: Next and
//! Previous of a chaser or a cue list, as the buttons do.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::function::ChaserAdvance;
use klight_model::vc::{VirtualConsole, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const CHASE: FunctionId = FunctionId(10);
const CUES: FunctionId = FunctionId(20);
const LIST: WidgetId = WidgetId(1);
const MS: u64 = 1000;

fn rig(on_beat: bool) -> Engine {
    let mut e = engine(test_show());
    for (id, t) in [(1, fixture(DIM1)), (2, fixture(DIM2)), (3, fixture(RGB))] {
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: scene(id, vec![explicit(t, intensity(1.0))], 0),
            },
        );
    }
    let chaser = Chaser {
        steps: (1..=3)
            .map(|i| ChaserStep {
                scene: FunctionId(i),
                hold: None,
                fade: None,
            })
            .collect(),
        hold: TimeValue::Beats(1.0),
        advance: ChaserAdvance::Manual,
        on_beat,
        ..Default::default()
    };
    let cues = CueList {
        cues: [(1.0, DIM1), (2.0, DIM2)]
            .map(|(n, d)| Cue {
                number: n,
                name: String::new(),
                values: vec![explicit(fixture(d), intensity(1.0))],
                timing: Timing {
                    delay: TimeValue::ZERO,
                    fade_in: TimeValue::ZERO,
                    fade_out: TimeValue::ZERO,
                },
                follow: CueFollow::Manual,
                move_in_black: None,
            })
            .to_vec(),
        move_in_black: false,
    };
    for (id, kind) in [
        (CHASE, FunctionKind::Chaser(chaser)),
        (CUES, FunctionKind::CueList(cues)),
    ] {
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: Function {
                    id,
                    folder: None,
                    name: "f".into(),
                    kind,
                },
            },
        );
    }
    ok(&mut e, 0, Command::SetBpm { bpm: 120.0 });
    e
}

fn position(e: &Engine, f: FunctionId) -> Option<u32> {
    e.snapshot()
        .state
        .active
        .iter()
        .find(|a| a.id == f)
        .and_then(|a| a.position)
}

fn step(e: &mut Engine, now: u64, id: FunctionId, forward: bool) {
    ok(e, now, Command::StepFunction { id, forward });
}

#[test]
fn next_starts_a_stopped_chaser_then_steps_and_previous_goes_back() {
    let mut e = rig(false);
    step(&mut e, 0, CHASE, true);
    e.tick(10 * MS);
    assert_eq!(position(&e, CHASE), Some(0));
    step(&mut e, 20 * MS, CHASE, true);
    e.tick(30 * MS);
    assert_eq!(position(&e, CHASE), Some(1));
    step(&mut e, 40 * MS, CHASE, false);
    e.tick(50 * MS);
    assert_eq!(position(&e, CHASE), Some(0));
}

#[test]
fn it_steps_a_cue_list_like_go_and_back() {
    let mut e = rig(false);
    step(&mut e, 0, CUES, true);
    e.tick(10 * MS);
    assert_eq!(position(&e, CUES), Some(0));
    step(&mut e, 20 * MS, CUES, true);
    e.tick(30 * MS);
    assert_eq!(position(&e, CUES), Some(1));
    step(&mut e, 40 * MS, CUES, false);
    e.tick(50 * MS);
    assert_eq!(position(&e, CUES), Some(0));
}

#[test]
fn a_chaser_that_changes_on_the_beat_waits_for_it() {
    let mut e = rig(true);
    step(&mut e, 0, CHASE, true);
    e.tick(10 * MS);
    // At 120 BPM the next beat is at 1 s.
    step(&mut e, 650 * MS, CHASE, true);
    e.tick(990 * MS);
    assert_eq!(position(&e, CHASE), Some(0));
    e.tick(1_000 * MS);
    assert_eq!(position(&e, CHASE), Some(1));
}

#[test]
fn other_functions_have_no_steps_and_unknown_ones_are_not_found() {
    let mut e = rig(false);
    let refused = err(
        &mut e,
        0,
        Command::StepFunction {
            id: FunctionId(1),
            forward: true,
        },
    );
    assert!(
        matches!(refused, CommandError::InvalidValue { .. }),
        "{refused:?}"
    );
    let missing = err(
        &mut e,
        0,
        Command::StepFunction {
            id: FunctionId(99),
            forward: true,
        },
    );
    assert!(
        matches!(missing, CommandError::NotFound { .. }),
        "{missing:?}"
    );
}

#[test]
fn pressing_the_cue_list_widget_is_next_for_a_chaser_too() {
    let mut e = rig(false);
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![Widget {
                    id: LIST,
                    kind: WidgetKind::CueList,
                    props: WidgetProps::default(),
                    function: Some(CHASE),
                    children: Vec::new(),
                }],
            },
        },
    );
    for (t, want) in [(10, 0), (20, 1), (30, 2), (40, 0)] {
        ok(&mut e, t * MS, Command::WidgetPress { id: LIST });
        ok(&mut e, t * MS, Command::WidgetRelease { id: LIST });
        e.tick((t + 5) * MS);
        assert_eq!(position(&e, CHASE), Some(want));
    }
}
