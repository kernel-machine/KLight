//! OS2L as a tempo source: one report per beat from DJ software (SPEC §8.4).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::music::{MusicClock, BEAT};
use klight_model::*;

const MS: u64 = 1_000;
/// A beat at 120 BPM.
const BEAT_US: u64 = 500 * MS;

fn clock() -> MusicClock {
    let mut c = MusicClock::new(100.0);
    c.select(0, SyncSource::Os2l);
    c
}

/// Beats `from..to` at 120 BPM, beat `n` falling at `n * BEAT_US`. Returns the
/// time of beat `to`.
fn beats(c: &mut MusicClock, from: i64, to: i64) -> u64 {
    for n in from..to {
        let at = n as u64 * BEAT_US;
        c.update(at);
        c.os2l_beat(at, 120.0, n, false, at);
    }
    to as u64 * BEAT_US
}

/// Where the clock is within the bar at `t`, in beats.
fn place(c: &MusicClock, t: u64) -> f64 {
    (c.beat_at(t) % (4 * BEAT)) as f64 / BEAT as f64
}

/// Distance between two places of a 4 beat bar.
fn apart(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(4.0);
    d.min(4.0 - d)
}

#[test]
fn the_first_beat_gives_tempo_and_place_in_the_bar() {
    let mut c = clock();
    c.os2l_beat(1_234 * MS, 128.0, 6, false, 1_234 * MS);
    assert_eq!(c.bpm(), 128.0);
    // A beat later (468.75 ms) any slewed error is gone.
    assert!(apart(place(&c, 1_702_750), 3.0) < 1e-6);
    let s = c.status();
    assert_eq!(s.source, TempoSource::Os2l);
    assert_eq!(s.sync_state(), SyncState::Following);
}

#[test]
fn a_beat_before_the_start_of_the_grid_counts_backwards() {
    let mut c = clock();
    c.os2l_beat(MS, 120.0, -3, false, MS);
    assert!(apart(place(&c, MS), 1.0) < 1e-6);
}

#[test]
fn a_report_read_late_is_moved_to_now() {
    let mut c = clock();
    // Read a quarter of a beat ago.
    c.os2l_beat(1_000 * MS, 120.0, 0, false, 875 * MS);
    assert!(apart(place(&c, 1_000 * MS), 0.25) < 1e-6);
}

#[test]
fn it_is_ignored_unless_chosen() {
    let mut c = MusicClock::new(100.0);
    c.os2l_beat(MS, 150.0, 1, true, MS);
    assert_eq!(c.bpm(), 100.0);
    assert_eq!(c.status().source, TempoSource::Internal);
}

#[test]
fn jitter_barely_moves_the_phase() {
    let mut c = clock();
    beats(&mut c, 0, 8);
    let mut last = c.beat_at(7 * BEAT_US);
    // Reports up to 40 ms early or late (0.08 beats).
    for n in 8..40_i64 {
        let jitter: i64 = [0, 40, -40, 25, -10, 35, -30, 5][(n % 8) as usize];
        let at = (n as u64 * BEAT_US).saturating_add_signed(jitter * 1_000);
        c.os2l_beat(at, 120.0, n, false, at);
        for t in (at..at + BEAT_US / 2).step_by(10_000) {
            let now = c.beat_at(t);
            assert!(now >= last, "the beat went back");
            last = now;
            let truth = (t as f64 / BEAT_US as f64) % 4.0;
            assert!(apart(place(&c, t), truth) < 0.1, "beat {n}: {t}");
        }
    }
}

#[test]
fn a_small_error_is_corrected_over_a_few_beats() {
    let mut c = clock();
    let t = beats(&mut c, 0, 4);
    // The song moved 100 ms (0.2 beats) later and stays there.
    for n in 4..12_i64 {
        let at = n as u64 * BEAT_US + 100 * MS;
        c.os2l_beat(at, 120.0, n, false, at);
    }
    let end = t + 8 * BEAT_US + 100 * MS;
    assert!(apart(place(&c, end), 0.0) < 0.01, "{}", place(&c, end));
}

#[test]
fn one_late_beat_moves_nothing() {
    let mut c = clock();
    let t = beats(&mut c, 0, 8);
    // Beat 8 arrives 300 ms late (0.6 beats): a stall of the network.
    let before = c.beat_at(t + 300 * MS);
    c.os2l_beat(t + 300 * MS, 120.0, 8, false, t + 300 * MS);
    assert_eq!(c.beat_at(t + 300 * MS), before);
    // The next one is on time.
    let next = t + BEAT_US;
    c.os2l_beat(next, 120.0, 9, false, next);
    assert!(apart(place(&c, next), 1.0) < 1e-3);
}

#[test]
fn two_beats_delivered_together_move_nothing() {
    let mut c = clock();
    let t = beats(&mut c, 0, 8);
    // Beats 8 and 9 arrive at once, 650 ms after beat 8 was due.
    let at = t + 650 * MS;
    let before = c.beat_at(at);
    c.os2l_beat(at, 120.0, 8, false, at);
    c.os2l_beat(at, 120.0, 9, false, at);
    assert_eq!(c.beat_at(at), before);
}

#[test]
fn a_jump_in_the_song_is_followed_at_once_when_it_says_so() {
    let mut c = clock();
    let t = beats(&mut c, 0, 8);
    let before = c.beat_at(t);
    // A hot cue: the next beat is the third of its bar.
    c.os2l_beat(t, 120.0, 66, true, t);
    assert!(apart(place(&c, t), 2.0) < 1e-6);
    assert!(c.beat_at(t) > before, "always forwards");
}

#[test]
fn a_jump_not_announced_is_followed_on_the_second_beat() {
    let mut c = clock();
    let t = beats(&mut c, 0, 8);
    c.os2l_beat(t, 120.0, 10, false, t);
    assert!(apart(place(&c, t), 0.0) < 1e-6);
    let next = t + BEAT_US;
    c.os2l_beat(next, 120.0, 11, false, next);
    assert!(apart(place(&c, next), 3.0) < 1e-6);
}

#[test]
fn the_tempo_changes_without_a_jump() {
    let mut c = clock();
    let t = beats(&mut c, 0, 8);
    let before = c.beat_at(t);
    c.os2l_beat(t, 126.0, 8, true, t);
    assert_eq!(c.bpm(), 126.0);
    assert_eq!(c.beat_at(t), before);
}

#[test]
fn silence_is_a_lost_source_that_keeps_running() {
    let mut c = clock();
    let last = beats(&mut c, 0, 8) - BEAT_US;
    // Two and a half beats at 120 BPM are 1.25 s.
    assert!(!c.update(last + 1_200 * MS));
    assert!(c.update(last + 1_300 * MS));
    let s = c.status();
    assert_eq!(s.sync_state(), SyncState::Lost);
    assert_eq!(s.bpm, 120.0);
    // Coming back, it locks at once.
    let back = last + 10_000 * MS;
    c.os2l_beat(back, 120.0, 1, false, back);
    assert!(apart(place(&c, back), 1.0) < 1e-6);
    assert_eq!(c.status().sync_state(), SyncState::Following);
}

#[test]
fn a_slow_song_is_not_lost_between_two_beats() {
    let mut c = clock();
    // 40 BPM: a beat every 1.5 s.
    c.os2l_beat(0, 40.0, 0, false, 0);
    for n in 1..6_u64 {
        let at = n * 1_500 * MS;
        assert!(!c.update(at - 1), "lost before beat {n}");
        c.os2l_beat(at, 40.0, n as i64, false, at);
    }
    assert!(c.update(5 * 1_500 * MS + 4_000 * MS));
}

#[test]
fn a_tap_takes_over_until_resumed() {
    let mut c = clock();
    let t = beats(&mut c, 0, 8);
    c.tap(t);
    c.os2l_beat(t + MS, 140.0, 8, true, t + MS);
    assert_eq!(c.bpm(), 120.0);
    assert_eq!(c.status().sync_state(), SyncState::Suspended);
    c.resume();
    c.os2l_beat(t + 2 * MS, 140.0, 8, false, t + 2 * MS);
    assert_eq!(c.bpm(), 140.0);
}

#[test]
fn a_restart_keeps_following_it() {
    let mut c = clock();
    beats(&mut c, 0, 8);
    let mut restored = MusicClock::new(90.0);
    restored.restore(MS, &c.status());
    let s = restored.status();
    assert_eq!(s.sync, SyncSource::Os2l);
    assert_eq!(s.sync_state(), SyncState::Lost);
    assert_eq!(s.bpm, 120.0);
}

fn report(bpm: f64, pos: i64, at_us: u64) -> Command {
    Command::Os2lBeat {
        bpm,
        pos,
        change: false,
        at_us,
    }
}

#[test]
fn the_engine_follows_it_and_refuses_what_it_cannot_honour() {
    let mut e = engine(test_show());
    ok(
        &mut e,
        0,
        Command::SetTempoSource {
            source: SyncSource::Os2l,
        },
    );
    let mut send = |source: CommandSource, command: Command| {
        e.apply(
            MS,
            CommandEnvelope {
                id: 0,
                source,
                command,
            },
        )
        .result
    };
    let time = CommandSource::TimeSource {
        name: "os2l:dj".into(),
    };
    // Only the inputs that measure the time report it: not even the buttons
    // of the same software.
    for source in [
        CommandSource::LocalUi,
        CommandSource::Os2l {
            device: "dj".into(),
        },
    ] {
        assert_eq!(
            send(source, report(150.0, 1, MS)).unwrap_err(),
            CommandError::NotPermitted
        );
    }
    for bpm in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(send(time.clone(), report(bpm, 1, MS)).is_err(), "{bpm}");
    }
    assert!(send(time.clone(), report(150.0, i64::MIN, u64::MAX)).is_ok());
    assert!(send(time, report(150.0, i64::MAX, 0)).is_ok());
    e.tick(2 * MS);
    let tempo = e.shared().snapshot.load().state.tempo.clone();
    assert_eq!(tempo.source, TempoSource::Os2l);
    assert_eq!(tempo.bpm, 150.0);
}
