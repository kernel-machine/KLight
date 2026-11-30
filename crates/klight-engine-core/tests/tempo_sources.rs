//! The tempo source the operator chooses, and what takes it over (SPEC §8.4).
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

const MS: u64 = 1_000;

fn tempo(e: &mut Engine, now: u64) -> TempoStatus {
    e.tick(now);
    e.shared().snapshot.load().state.tempo.clone()
}

fn choose(e: &mut Engine, now: u64, source: SyncSource) {
    ok(e, now, Command::SetTempoSource { source });
}

fn from(e: &mut Engine, now: u64, source: CommandSource, command: Command) -> CommandResult {
    e.apply(
        now,
        CommandEnvelope {
            id: 0,
            source,
            command,
        },
    )
}

fn clock_source() -> CommandSource {
    CommandSource::TimeSource {
        name: "midi:test".into(),
    }
}

/// Sends MIDI clock at `bpm` from `from_us` for `beats` beats; returns the time
/// of the next pulse.
fn midi_clock(e: &mut Engine, from_us: u64, bpm: f64, beats: u64) -> u64 {
    let period = 60_000_000.0 / (bpm * 24.0);
    let at = |i: u64| from_us + (i as f64 * period).round() as u64;
    for i in 0..beats * 24 {
        let r = from(
            e,
            at(i),
            clock_source(),
            Command::ClockPulse { at_us: at(i) },
        );
        assert!(r.result.is_ok());
    }
    at(beats * 24)
}

#[test]
fn the_default_source_is_tap_and_midi_clock_is_ignored() {
    let mut e = engine(test_show());
    let t = midi_clock(&mut e, 0, 150.0, 2);
    let s = tempo(&mut e, t);
    assert_eq!(s.sync, SyncSource::Tap);
    assert_eq!(s.bpm, 120.0);
    assert_eq!(s.source, TempoSource::Internal);
    assert_eq!(s.sync_state(), SyncState::Off);
}

#[test]
fn a_chosen_midi_clock_is_followed_and_its_loss_freewheels() {
    let mut e = engine(test_show());
    choose(&mut e, 0, SyncSource::MidiClock);
    assert_eq!(tempo(&mut e, 0).sync_state(), SyncState::Waiting);
    let t = midi_clock(&mut e, MS, 150.0, 2);
    let s = tempo(&mut e, t);
    assert!((s.bpm - 150.0).abs() < 0.2, "{}", s.bpm);
    assert_eq!(s.source, TempoSource::MidiClock);
    assert_eq!(s.sync_state(), SyncState::Following);
    let s = tempo(&mut e, t + 2_000 * MS);
    assert_eq!(s.sync_state(), SyncState::Lost);
    assert!((s.bpm - 150.0).abs() < 0.2, "{}", s.bpm);
}

#[test]
fn a_tap_suspends_the_chosen_source_until_it_is_resumed() {
    let mut e = engine(test_show());
    choose(&mut e, 0, SyncSource::MidiClock);
    let t = midi_clock(&mut e, MS, 150.0, 2);
    // One tap is enough to take over, at the tempo it found.
    ok(&mut e, t, Command::TapTempo);
    let s = tempo(&mut e, t);
    assert_eq!(s.sync_state(), SyncState::Suspended);
    assert_eq!(s.source, TempoSource::Tap);
    ok(&mut e, t + 600 * MS, Command::TapTempo);
    // No timeout: a minute of clock later the operator still has the tempo.
    let t = midi_clock(&mut e, t + 700 * MS, 150.0, 150);
    let s = tempo(&mut e, t);
    assert_eq!(s.bpm, 100.0);
    assert_eq!(s.sync_state(), SyncState::Suspended);
    assert!(!s.freewheel);
    ok(&mut e, t, Command::ResumeSync);
    // The first pulse after resuming is enough: the clock never stopped
    // being measured.
    let t = midi_clock(&mut e, t, 150.0, 1);
    let s = tempo(&mut e, t);
    assert!((s.bpm - 150.0).abs() < 0.2, "{}", s.bpm);
    assert_eq!(s.sync_state(), SyncState::Following);
}

#[test]
fn a_manual_bpm_suspends_too_and_choosing_a_source_resumes() {
    let mut e = engine(test_show());
    choose(&mut e, 0, SyncSource::MidiClock);
    ok(&mut e, MS, Command::SetBpm { bpm: 90.0 });
    let t = midi_clock(&mut e, 2 * MS, 150.0, 2);
    let s = tempo(&mut e, t);
    assert_eq!(s.bpm, 90.0);
    assert_eq!(s.sync_state(), SyncState::Suspended);
    // Choosing the same source again resumes it.
    choose(&mut e, t, SyncSource::MidiClock);
    let t = midi_clock(&mut e, t, 150.0, 2);
    assert_eq!(tempo(&mut e, t).sync_state(), SyncState::Following);
}

#[test]
fn choosing_tap_leaves_the_source_and_keeps_the_tempo() {
    let mut e = engine(test_show());
    choose(&mut e, 0, SyncSource::MidiClock);
    let t = midi_clock(&mut e, MS, 150.0, 2);
    let beat = e.shared().beat.load(std::sync::atomic::Ordering::Relaxed);
    choose(&mut e, t, SyncSource::Tap);
    let s = tempo(&mut e, t + 3_000 * MS);
    assert!((s.bpm - 150.0).abs() < 0.2, "{}", s.bpm);
    assert_eq!(s.source, TempoSource::Internal);
    assert!(!s.freewheel);
    assert!(e.shared().beat.load(std::sync::atomic::Ordering::Relaxed) >= beat);
    // Nothing to resume: harmless (a mapped button may be pressed any time).
    ok(&mut e, t + 3_000 * MS, Command::ResumeSync);
}

#[test]
fn automation_cannot_take_over_or_change_the_chosen_source() {
    let mut e = engine(test_show());
    choose(&mut e, 0, SyncSource::MidiClock);
    let auto = || CommandSource::Automation {
        name: "sync".into(),
    };
    for command in [
        Command::TapTempo,
        Command::SetBpm { bpm: 90.0 },
        Command::SetTempoSource {
            source: SyncSource::Tap,
        },
        Command::ResumeSync,
    ] {
        let r = from(&mut e, MS, auto(), command.clone());
        assert_eq!(r.result, Err(CommandError::NotPermitted), "{command:?}");
    }
    assert_eq!(tempo(&mut e, MS).sync, SyncSource::MidiClock);
    // With Tap chosen automation may set the tempo, as before.
    choose(&mut e, 2 * MS, SyncSource::Tap);
    let r = from(&mut e, 3 * MS, auto(), Command::SetBpm { bpm: 90.0 });
    assert!(r.result.is_ok());
    assert_eq!(tempo(&mut e, 3 * MS).bpm, 90.0);
}

/// Time reports drive the clock: only the inputs that measure them may send
/// them, not a client of the API, a controller or automation.
#[test]
fn only_time_sources_report_the_time() {
    let mut e = link_engine(test_show());
    let others = [
        CommandSource::LocalUi,
        CommandSource::Remote {
            client: ClientId(1),
        },
        CommandSource::Midi {
            device: "pad".into(),
        },
        CommandSource::Osc {
            device: "desk".into(),
        },
        CommandSource::Automation {
            name: "sync".into(),
        },
    ];
    let link = Command::LinkTempo {
        bpm: 150.0,
        beat: 1.5,
        at_us: MS,
    };
    for (sync, report) in [
        (SyncSource::Link, link),
        (SyncSource::MidiClock, Command::ClockPulse { at_us: MS }),
    ] {
        choose(&mut e, MS, sync);
        let before = tempo(&mut e, MS);
        for source in &others {
            let r = from(&mut e, MS, source.clone(), report.clone());
            assert_eq!(r.result, Err(CommandError::NotPermitted), "{source:?}");
        }
        assert_eq!(tempo(&mut e, MS), before);
        for source in [clock_source(), CommandSource::Internal] {
            let r = from(&mut e, MS, source, report.clone());
            assert!(r.result.is_ok(), "{:?}", r.result);
        }
    }
}

#[test]
fn console_widgets_take_over_and_resume() {
    let mut e = engine(test_show());
    let button = |id, action| Widget {
        id: WidgetId(id),
        kind: WidgetKind::Button { action },
        props: WidgetProps::default(),
        function: None,
        children: Vec::new(),
    };
    ok(
        &mut e,
        0,
        Command::SetVirtualConsole {
            console: VirtualConsole {
                widgets: vec![
                    button(1, ButtonAction::TapTempo),
                    button(2, ButtonAction::ResumeSync),
                ],
            },
        },
    );
    choose(&mut e, 0, SyncSource::MidiClock);
    ok(&mut e, MS, Command::WidgetPress { id: WidgetId(1) });
    assert_eq!(tempo(&mut e, MS).sync_state(), SyncState::Suspended);
    ok(&mut e, 2 * MS, Command::WidgetPress { id: WidgetId(2) });
    assert_eq!(tempo(&mut e, 2 * MS).sync_state(), SyncState::Waiting);
}

#[test]
fn a_restart_restores_the_choice_and_the_suspension() {
    let mut e = engine(test_show());
    choose(&mut e, 0, SyncSource::MidiClock);
    ok(&mut e, MS, Command::SetBpm { bpm: 90.0 });
    e.tick(MS);
    let state = e.shared().snapshot.load().state.clone();
    let mut restarted = engine(test_show());
    assert!(restarted.restore(0, &state).is_empty());
    let s = tempo(&mut restarted, MS);
    assert_eq!(s.sync, SyncSource::MidiClock);
    assert_eq!(s.sync_state(), SyncState::Suspended);
    assert_eq!(s.bpm, 90.0);
}

#[test]
fn a_normal_start_goes_back_to_tap_keeping_the_tempo() {
    let mut e = engine(test_show());
    choose(&mut e, 0, SyncSource::MidiClock);
    let t = midi_clock(&mut e, MS, 150.0, 2);
    e.tick(t);
    let mut state = e.shared().snapshot.load().state.clone();
    state.tempo.reset_sync();
    let mut restarted = engine(test_show());
    restarted.restore(0, &state);
    let s = tempo(&mut restarted, 5_000 * MS);
    assert_eq!(s.sync, SyncSource::Tap);
    assert_eq!(s.source, TempoSource::Internal);
    assert!(!s.freewheel);
    assert!((s.bpm - 150.0).abs() < 0.2, "{}", s.bpm);
}
