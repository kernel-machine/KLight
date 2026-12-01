//! Following an Ableton Link session: tempo and phase lock (SPEC §8.4). All
//! on a virtual clock.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::music::{MusicClock, BEAT};
use klight_engine_core::Engine;
use klight_model::*;
use proptest::prelude::*;

const MS: u64 = 1_000;
/// How often the driver reports.
const REPORT_US: u64 = 20 * MS;

/// A Link session: `beat` at time 0, then a steady tempo.
#[derive(Clone, Copy)]
struct Session {
    bpm: f64,
    beat: f64,
}

impl Session {
    fn beat_at(&self, t_us: u64) -> f64 {
        self.beat + t_us as f64 * self.bpm / 60e6
    }

    /// Reports to the clock from `from` to `to`; returns `to`.
    fn drive(&self, c: &mut MusicClock, from: u64, to: u64) -> u64 {
        let mut t = from;
        while t < to {
            c.link(t, self.bpm, self.beat_at(t), t);
            c.update(t);
            t += REPORT_US;
        }
        to
    }

    /// How far the clock is from the session within the bar, in beats
    /// (positive: the clock is behind).
    fn error(&self, c: &MusicClock, t: u64) -> f64 {
        let local = c.beat_at(t) as f64 / BEAT as f64;
        let d = (self.beat_at(t) - local).rem_euclid(4.0);
        if d > 2.0 {
            d - 4.0
        } else {
            d
        }
    }
}

fn linked() -> MusicClock {
    let mut c = MusicClock::new(100.0);
    c.select(0, SyncSource::Link);
    c
}

#[test]
fn locks_to_the_tempo_and_the_bar_phase_of_a_session() {
    let mut c = linked();
    // Link counts its own beats: only their place in the bar matters.
    let s = Session {
        bpm: 120.0,
        beat: -37.4,
    };
    let t = s.drive(&mut c, MS, 2_000 * MS);
    assert_eq!(c.bpm(), 120.0);
    assert!(s.error(&c, t).abs() < 0.001, "{}", s.error(&c, t));
    assert_eq!(c.status().sync_state(), SyncState::Following);
}

#[test]
fn a_late_report_gives_the_same_beat() {
    let s = Session {
        bpm: 128.0,
        beat: 2.5,
    };
    let (measured, late) = (1_000 * MS, 1_020 * MS);
    let mut at_once = linked();
    at_once.link(measured, s.bpm, s.beat_at(measured), measured);
    let mut delayed = linked();
    delayed.link(late, s.bpm, s.beat_at(measured), measured);
    let (a, b) = (at_once.beat_at(late), delayed.beat_at(late));
    // The two clocks may have started on different bars.
    let d = a.abs_diff(b) % (4 * BEAT);
    assert!(d.min(4 * BEAT - d) < BEAT / 100_000, "{a} {b}");
    assert!(s.error(&delayed, late).abs() < 0.001);
}

#[test]
fn a_report_from_the_future_is_taken_as_measured_now() {
    let mut c = linked();
    c.link(1_000 * MS, 120.0, 0.0, 5_000 * MS);
    assert!(c.beat_at(1_000 * MS) % (4 * BEAT) < BEAT / 100_000);
}

#[test]
fn a_tempo_change_is_followed_without_a_phase_jump() {
    let mut c = linked();
    let a = Session {
        bpm: 120.0,
        beat: 0.0,
    };
    let t = a.drive(&mut c, MS, 2_000 * MS);
    let b = Session {
        bpm: 90.0,
        beat: a.beat_at(t) - t as f64 * 90.0 / 60e6,
    };
    let before = c.beat_at(t);
    c.link(t, b.bpm, b.beat_at(t), t);
    assert!(c.beat_at(t).abs_diff(before) < BEAT / 1000);
    assert_eq!(c.bpm(), 90.0);
    let t = b.drive(&mut c, t, t + 2_000 * MS);
    assert!(b.error(&c, t).abs() < 0.001);
}

#[test]
fn a_tempo_wobble_below_a_hundredth_of_bpm_is_ignored() {
    let mut c = linked();
    c.link(MS, 120.0, 0.0, MS);
    c.link(21 * MS, 120.004, 0.04, 21 * MS);
    assert_eq!(c.bpm(), 120.0);
    c.link(41 * MS, 120.02, 0.08, 41 * MS);
    assert_eq!(c.bpm(), 120.02);
}

#[test]
fn a_small_phase_error_is_slewed_out_smoothly() {
    for offset in [0.2, -0.2] {
        let mut c = linked();
        let s = Session {
            bpm: 120.0,
            beat: 0.0,
        };
        let t = s.drive(&mut c, MS, 2_000 * MS);
        // The session moves by a fifth of a beat.
        let moved = Session { beat: offset, ..s };
        let mut last_error = moved.error(&c, t).abs();
        assert!((last_error - 0.2).abs() < 0.001);
        let mut last_beat = c.beat_at(t);
        let mut now = t;
        for _ in 0..200 {
            c.link(now, moved.bpm, moved.beat_at(now), now);
            // No jump at the report, and never backwards in between.
            assert!(c.beat_at(now) >= last_beat);
            assert!(c.beat_at(now) - last_beat < BEAT / 10, "{offset}");
            last_beat = c.beat_at(now);
            now += REPORT_US;
            let error = moved.error(&c, now).abs();
            assert!(error <= last_error + 1e-6, "{offset}: {error}");
            last_error = error;
        }
        assert!(last_error < 0.001, "{offset}: {last_error}");
    }
}

/// The first report followed (after choosing Link, or after Sync gives the
/// tempo back) corrects a small error like any other: without a jump.
#[test]
fn locking_again_slews_a_small_phase_error() {
    for offset in [0.2, -0.2] {
        let mut c = linked();
        let s = Session {
            bpm: 120.0,
            beat: 0.0,
        };
        let t = s.drive(&mut c, MS, 2_000 * MS);
        c.tap(t);
        let moved = Session { beat: offset, ..s };
        let t = moved.drive(&mut c, t, t + 2_000 * MS);
        c.resume();
        let before = c.beat_at(t);
        c.link(t, moved.bpm, moved.beat_at(t), t);
        assert!(c.beat_at(t).abs_diff(before) < BEAT / 1000, "{offset}");
        let t = moved.drive(&mut c, t, t + 4_000 * MS);
        assert!(moved.error(&c, t).abs() < 0.001, "{offset}");
    }
}

#[test]
fn a_large_phase_error_is_aligned_at_once_forwards() {
    for offset in [1.5, -1.5, -0.3] {
        let mut c = linked();
        let s = Session {
            bpm: 120.0,
            beat: 0.0,
        };
        let t = s.drive(&mut c, MS, 2_000 * MS);
        let moved = Session { beat: offset, ..s };
        let before = c.beat_at(t);
        c.link(t, moved.bpm, moved.beat_at(t), t);
        assert!(c.beat_at(t) >= before, "{offset}");
        assert!(c.beat_at(t) - before < 4 * BEAT, "{offset}");
        assert!(moved.error(&c, t).abs() < 0.001, "{offset}");
    }
}

#[test]
fn a_tap_holds_the_tempo_until_link_is_resumed() {
    let mut c = linked();
    let s = Session {
        bpm: 120.0,
        beat: 0.0,
    };
    let t = s.drive(&mut c, MS, 2_000 * MS);
    c.tap(t);
    c.tap(t + 600 * MS);
    let t = s.drive(&mut c, t + 600 * MS, t + 30_000 * MS);
    assert_eq!(c.bpm(), 100.0);
    assert_eq!(c.status().sync_state(), SyncState::Suspended);
    c.resume();
    let t = s.drive(&mut c, t, t + 2_000 * MS);
    assert_eq!(c.bpm(), 120.0);
    assert!(s.error(&c, t).abs() < 0.001);
    assert_eq!(c.status().sync_state(), SyncState::Following);
}

#[test]
fn a_lost_session_freewheels_at_the_last_tempo_and_comes_back() {
    let mut c = linked();
    let s = Session {
        bpm: 132.0,
        beat: 0.0,
    };
    let t = s.drive(&mut c, MS, 2_000 * MS);
    assert!(!c.update(t + 900 * MS));
    assert!(c.update(t + 1_100 * MS));
    assert_eq!(c.status().sync_state(), SyncState::Lost);
    assert_eq!(c.bpm(), 132.0);
    let t = s.drive(&mut c, t + 5_000 * MS, t + 6_000 * MS);
    assert_eq!(c.status().sync_state(), SyncState::Following);
    assert!(s.error(&c, t).abs() < 0.001);
}

#[test]
fn reports_are_ignored_unless_link_is_chosen() {
    let mut c = MusicClock::new(100.0);
    c.link(MS, 150.0, 1.0, MS);
    assert_eq!(c.bpm(), 100.0);
    c.select(MS, SyncSource::MidiClock);
    c.link(2 * MS, 150.0, 1.0, 2 * MS);
    assert_eq!(c.bpm(), 100.0);
}

#[test]
fn the_engine_follows_link_reports_and_publishes_changes_only() {
    let mut e = link_engine(test_show());
    ok(
        &mut e,
        0,
        Command::SetTempoSource {
            source: SyncSource::Link,
        },
    );
    let report = |e: &mut Engine, t: u64, bpm: f64| {
        let r = e.apply(
            t,
            CommandEnvelope {
                id: 0,
                source: CommandSource::TimeSource {
                    name: "link".into(),
                },
                command: Command::LinkTempo {
                    bpm,
                    beat: t as f64 * bpm / 60e6,
                    at_us: t,
                },
            },
        );
        assert!(r.result.is_ok());
        e.tick(t);
        e.shared().snapshot.load().seq
    };
    let seq = report(&mut e, 20 * MS, 140.0);
    assert_eq!(e.shared().snapshot.load().state.tempo.bpm, 140.0);
    // Fifty reports a second that change nothing publish nothing.
    for i in 2..50 {
        assert_eq!(report(&mut e, i * 20 * MS, 140.0), seq);
    }
    assert!(report(&mut e, 1_000 * MS, 141.0) > seq);
}

/// A command as the Link driver sends it.
fn report_from_link(e: &mut Engine, t: u64, command: Command) -> CommandResult {
    e.apply(
        t,
        CommandEnvelope {
            id: 0,
            source: CommandSource::TimeSource {
                name: "link".into(),
            },
            command,
        },
    )
}

#[test]
fn an_engine_without_a_link_driver_refuses_link() {
    let mut e = engine(test_show());
    let error = err(
        &mut e,
        0,
        Command::SetTempoSource {
            source: SyncSource::Link,
        },
    );
    assert!(
        matches!(error, CommandError::InvalidValue { .. }),
        "{error:?}"
    );
    e.tick(MS);
    assert_eq!(e.shared().snapshot.load().state.tempo.sync, SyncSource::Tap);
}

#[test]
fn restoring_link_without_a_driver_goes_back_to_tap_and_says_so() {
    let mut e = link_engine(test_show());
    ok(
        &mut e,
        0,
        Command::SetTempoSource {
            source: SyncSource::Link,
        },
    );
    let r = report_from_link(
        &mut e,
        MS,
        Command::LinkTempo {
            bpm: 140.0,
            beat: 0.0,
            at_us: MS,
        },
    );
    assert!(r.result.is_ok());
    e.tick(MS);
    let state = e.shared().snapshot.load().state.clone();

    let mut restarted = engine(test_show());
    let warnings = restarted.restore(0, &state);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("Ableton Link"), "{warnings:?}");
    restarted.tick(MS);
    let tempo = restarted.shared().snapshot.load().state.tempo.clone();
    assert_eq!(tempo.sync_state(), SyncState::Off);
    assert_eq!(tempo.source, TempoSource::Internal);
    assert_eq!(tempo.bpm, 140.0);

    // With a driver the choice survives.
    let mut restarted = link_engine(test_show());
    assert!(restarted.restore(0, &state).is_empty());
    restarted.tick(MS);
    assert_eq!(
        restarted.shared().snapshot.load().state.tempo.sync,
        SyncSource::Link
    );
}

#[test]
fn nonsense_reports_are_refused() {
    let mut e = engine(test_show());
    for (bpm, beat) in [(0.0, 1.0), (f64::NAN, 1.0), (120.0, f64::INFINITY)] {
        let command = Command::LinkTempo {
            bpm,
            beat,
            at_us: 0,
        };
        let r = report_from_link(&mut e, MS, command);
        assert!(
            matches!(r.result, Err(CommandError::InvalidValue { .. })),
            "{:?}",
            r.result
        );
    }
}

proptest! {
    /// Whatever the session says, the beat never goes backwards.
    #[test]
    fn link_never_moves_the_beat_backwards(
        reports in prop::collection::vec(
            (30.0f64..300.0, -100.0f64..100.0, 1u64..2_000_000, 0u64..50_000),
            1..60,
        ),
    ) {
        let mut c = linked();
        let mut now = 0u64;
        let mut last = 0u64;
        for (bpm, beat, gap, age) in reports {
            // Between reports.
            let mid = c.beat_at(now + gap / 2);
            prop_assert!(mid >= last);
            now += gap;
            let before = c.beat_at(now);
            prop_assert!(before >= mid);
            c.link(now, bpm, beat, now.saturating_sub(age));
            prop_assert!(c.beat_at(now) >= before);
            last = c.beat_at(now);
        }
    }
}
