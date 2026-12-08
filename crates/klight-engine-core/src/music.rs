//! Musical clock: BPM, beat, bar and phase, with exact integer arithmetic.
//!
//! Beat positions are fixed point (32 fractional bits). The clock is
//! anchored at `(anchor_us, anchor_beat)`; changing the BPM re-anchors at the
//! current position, so the phase never jumps. Only the source the operator
//! chose drives the clock, and a tap or a manual BPM suspends it until it is
//! resumed. If the followed source disappears, the clock freewheels at the
//! last known BPM.

use klight_model::{SyncSource, TempoSource, TempoStatus};

/// One beat in fixed point.
pub const BEAT: u64 = 1 << 32;

const MIN_BPM_MILLI: u32 = 20_000;
const MAX_BPM_MILLI: u32 = 400_000;
/// A tap after this gap starts a new tap sequence.
const TAP_RESET_US: u64 = 2_000_000;
/// External sources silent for longer than this are considered lost.
const SOURCE_TIMEOUT_US: u64 = 1_000_000;
const MIDI_PPQ: usize = 24;
/// Pulses the tempo is fitted over: two beats. A longer window averages the
/// jitter of the pulses (a USB host under load) away, a shorter one follows a
/// change of tempo sooner.
const MIDI_WINDOW: usize = 2 * MIDI_PPQ + 1;
/// Link and OS2L tempo changes smaller than this (0.01 BPM) are ignored.
const REPORT_BPM_STEP_MILLI: u32 = 10;

#[derive(Debug, Clone)]
pub struct MusicClock {
    bpm_milli: u32,
    anchor_us: u64,
    anchor_beat: u64,
    source: TempoSource,
    freewheel: bool,
    last_source_us: u64,
    taps: [u64; 8],
    tap_len: usize,
    pulses: [u64; MIDI_WINDOW],
    pulse_len: usize,
    /// The smoothed tempo of the MIDI clock, in millionths of a BPM; 0 until
    /// the first fit.
    smooth_ubpm: u64,
    beats_per_bar: u8,
    selected: SyncSource,
    /// The operator suspended the chosen source.
    held: bool,
    /// Beats (fixed point, signed) added evenly over `slew_us` from the
    /// anchor, to correct a small phase error without a jump.
    slew: i64,
    slew_us: u64,
    /// How far ahead, within the bar, the last OS2L beat put the clock when
    /// that was too far to follow at once: a second beat has to agree.
    suspect: Option<u64>,
}

impl Default for MusicClock {
    fn default() -> Self {
        Self::new(120.0)
    }
}

/// Converts a BPM to milli-BPM, clamped to the supported range.
pub fn bpm_to_milli(bpm: f64) -> u32 {
    if !bpm.is_finite() {
        return 120_000;
    }
    let m = (bpm * 1000.0).round();
    if m <= f64::from(MIN_BPM_MILLI) {
        MIN_BPM_MILLI
    } else if m >= f64::from(MAX_BPM_MILLI) {
        MAX_BPM_MILLI
    } else {
        m as u32
    }
}

/// Converts a duration in beats to fixed point.
pub fn beats_to_fixed(beats: f32) -> u64 {
    if !beats.is_finite() || beats <= 0.0 {
        return 0;
    }
    let v = f64::from(beats) * BEAT as f64;
    if v >= u64::MAX as f64 {
        u64::MAX
    } else {
        v.round() as u64
    }
}

/// The first multiple of `len` (fixed point) strictly after `beat`: where a
/// change that waits for the next beat, bar... of the show takes place. A
/// press exactly on a boundary waits for the next one.
pub fn next_boundary(beat: u64, len: u64) -> u64 {
    let len = len.max(1);
    (beat - beat % len).saturating_add(len)
}

/// The beat (fixed point) nearest to `beat` on the grid of a time `len`
/// beats long: the whole beats, or the multiples of `len` if it is shorter.
/// A step or a cycle that starts counting there falls on the beats, and on
/// the taps, which are beats (SPEC §8.4).
pub fn on_grid(beat: u64, len: u64) -> u64 {
    let unit = len.clamp(1, BEAT);
    let below = beat - beat % unit;
    if beat - below >= unit - unit / 2 {
        below.saturating_add(unit)
    } else {
        below
    }
}

impl MusicClock {
    pub fn new(bpm: f64) -> Self {
        Self {
            bpm_milli: bpm_to_milli(bpm),
            anchor_us: 0,
            anchor_beat: 0,
            source: TempoSource::Internal,
            freewheel: false,
            last_source_us: 0,
            taps: [0; 8],
            tap_len: 0,
            pulses: [0; MIDI_WINDOW],
            pulse_len: 0,
            smooth_ubpm: 0,
            beats_per_bar: 4,
            selected: SyncSource::Tap,
            held: false,
            slew: 0,
            slew_us: 0,
            suspect: None,
        }
    }

    pub fn selected(&self) -> SyncSource {
        self.selected
    }

    /// Chooses the tempo source and gives it the clock. The tempo stays until
    /// the new source reports one.
    pub fn select(&mut self, now_us: u64, source: SyncSource) {
        self.held = false;
        if source == self.selected {
            return;
        }
        self.selected = source;
        self.pulse_len = 0;
        self.smooth_ubpm = 0;
        self.suspect = None;
        if self.source.is_external() {
            self.set_bpm(now_us, self.bpm_milli);
            self.source = TempoSource::Internal;
            self.freewheel = false;
        }
    }

    /// Ends the operator's takeover: the chosen source drives the clock again.
    pub fn resume(&mut self) {
        self.held = false;
    }

    /// The operator takes the tempo over from an external source.
    fn take_over(&mut self, now_us: u64) {
        if self.selected != SyncSource::Tap {
            self.held = true;
            self.set_bpm(now_us, self.bpm_milli);
        }
    }

    pub fn bpm(&self) -> f64 {
        f64::from(self.bpm_milli) / 1000.0
    }

    /// Beat position at `t_us` (fixed point). Times before the anchor clamp to it.
    pub fn beat_at(&self, t_us: u64) -> u64 {
        let dt = u128::from(t_us.saturating_sub(self.anchor_us));
        // beats = dt * bpm_milli / 60e9 ; fixed = beats << 32
        let num = (dt * u128::from(self.bpm_milli)) << 32;
        let delta = num / 60_000_000_000u128;
        let beat = self
            .anchor_beat
            .saturating_add(u64::try_from(delta).unwrap_or(u64::MAX));
        if self.slew == 0 {
            return beat;
        }
        let len = self.slew_us.max(1);
        let done = dt.min(u128::from(len)) as i128;
        let slewed = i128::from(self.slew) * done / i128::from(len);
        // At most a quarter of a beat over a beat: slower than the tempo, so
        // a negative correction never turns the clock back.
        beat.saturating_add_signed(slewed as i64)
    }

    /// Microseconds corresponding to `beats` (fixed point) at the current tempo.
    pub fn beats_to_us(&self, beats: u64) -> u64 {
        let us = (u128::from(beats) * 60_000_000_000u128 / u128::from(self.bpm_milli.max(1))) >> 32;
        u64::try_from(us).unwrap_or(u64::MAX)
    }

    /// Sets the tempo without a phase jump.
    pub fn set_bpm(&mut self, now_us: u64, bpm_milli: u32) {
        let bpm_milli = bpm_milli.clamp(MIN_BPM_MILLI, MAX_BPM_MILLI);
        let beat = self.beat_at(now_us);
        self.anchor(now_us.max(self.anchor_us), beat);
        self.bpm_milli = bpm_milli;
    }

    /// Puts the beat position `beat` at `at_us`, ending any phase correction.
    fn anchor(&mut self, at_us: u64, beat: u64) {
        self.anchor_us = at_us;
        self.anchor_beat = beat;
        self.slew = 0;
    }

    pub fn set_manual_bpm(&mut self, now_us: u64, bpm: f64) {
        self.take_over(now_us);
        self.set_bpm(now_us, bpm_to_milli(bpm));
        self.source = TempoSource::Internal;
        self.freewheel = false;
    }

    /// Registers a tap. From the second tap the tempo follows the average
    /// interval and the phase is aligned so that the tap falls on a beat.
    pub fn tap(&mut self, now_us: u64) {
        if self.selected != SyncSource::Tap {
            // One tap is enough to take over.
            self.take_over(now_us);
            self.source = TempoSource::Tap;
            self.freewheel = false;
        }
        let last = self
            .tap_len
            .checked_sub(1)
            .and_then(|i| self.taps.get(i))
            .copied();
        if last.is_none_or(|l| now_us.saturating_sub(l) > TAP_RESET_US || now_us < l) {
            self.tap_len = 0;
        }
        if self.tap_len == self.taps.len() {
            self.taps.rotate_left(1);
            self.tap_len -= 1;
        }
        if let Some(slot) = self.taps.get_mut(self.tap_len) {
            *slot = now_us;
            self.tap_len += 1;
        }
        if self.tap_len >= 2 {
            let first = self.taps.first().copied().unwrap_or(now_us);
            let intervals = (self.tap_len - 1) as u64;
            let avg = now_us.saturating_sub(first) / intervals.max(1);
            if avg > 0 {
                let milli = (60_000_000_000u64 + avg / 2) / avg;
                self.set_bpm(now_us, u32::try_from(milli).unwrap_or(MAX_BPM_MILLI));
            }
            // Align phase: the tap is a beat.
            let b = self.beat_at(now_us);
            let rounded = (b + BEAT / 2) & !(BEAT - 1);
            self.anchor(now_us, rounded);
            self.source = TempoSource::Tap;
            self.freewheel = false;
        }
    }

    /// MIDI clock pulse (24 per quarter note). Ignored unless MIDI clock is
    /// chosen; while suspended it is measured but does not drive the clock.
    pub fn clock_pulse(&mut self, at_us: u64) {
        if self.selected != SyncSource::MidiClock {
            return;
        }
        let last = self
            .pulse_len
            .checked_sub(1)
            .and_then(|i| self.pulses.get(i))
            .copied();
        if last.is_some_and(|l| at_us < l || at_us - l > SOURCE_TIMEOUT_US) {
            self.pulse_len = 0;
            self.smooth_ubpm = 0;
        }
        if self.pulse_len == self.pulses.len() {
            self.pulses.rotate_left(1);
            self.pulse_len -= 1;
        }
        if let Some(slot) = self.pulses.get_mut(self.pulse_len) {
            *slot = at_us;
            self.pulse_len += 1;
        }
        self.last_source_us = at_us;
        if !self.held && self.pulse_len >= MIDI_PPQ / 2 {
            if let Some(fit) = self.fitted_ubpm() {
                // The fit of one pulse still shakes with the jitter of the
                // pulses: smooth it (1/8 a pulse, a quarter of a beat to
                // follow most of a change) and ignore what is left below
                // 0.05 BPM.
                self.smooth_ubpm = if self.smooth_ubpm == 0 {
                    fit
                } else {
                    (self.smooth_ubpm * 7 + fit) / 8
                };
                let milli = u32::try_from((self.smooth_ubpm + 500) / 1000).unwrap_or(MAX_BPM_MILLI);
                if milli.abs_diff(self.bpm_milli) >= 50 || self.source != TempoSource::MidiClock {
                    self.set_bpm(at_us, milli);
                }
            }
            self.source = TempoSource::MidiClock;
            self.freewheel = false;
        }
    }

    /// The tempo of the pulses in the window, from the straight line that
    /// fits their times best (least squares): the jitter of one pulse moves
    /// it far less than it moves the interval between the first and the last.
    fn fitted_ubpm(&self) -> Option<u64> {
        let times = self.pulses.get(..self.pulse_len)?;
        let first = *times.first()?;
        let n = i128::try_from(times.len()).ok()?;
        // Pulse i sits at x = 2i - (n - 1), so the x sum to zero and the
        // slope is 2 * sum(x * t) / sum(x * x), in microseconds a pulse.
        let (mut sxt, mut sxx) = (0_i128, 0_i128);
        for (i, t) in times.iter().enumerate() {
            let x = 2 * i128::try_from(i).ok()? - (n - 1);
            sxt += x * i128::from(t - first);
            sxx += x * x;
        }
        if sxt <= 0 {
            return None;
        }
        // bpm = 60e6 / (24 * period), period = 2 * sxt / sxx.
        let ubpm = (1_250_000_000_000_i128 * sxx + sxt / 2) / sxt;
        u64::try_from(ubpm).ok()
    }

    /// Ableton Link report: the session was at `beat`, at tempo `bpm`, at
    /// time `at_us`. Ignored unless Link is chosen; while suspended it only
    /// shows the session is still there.
    ///
    /// The tempo is followed without a phase jump. Only the place of the beat
    /// within the bar is meaningful: an error up to a quarter of a beat is
    /// corrected over the next beat, a larger one at once, and always
    /// forwards, so the beat position never decreases.
    pub fn link(&mut self, now_us: u64, bpm: f64, beat: f64, at_us: u64) {
        if self.selected != SyncSource::Link || !beat.is_finite() {
            return;
        }
        self.last_source_us = now_us;
        if self.held {
            return;
        }
        // Locking, the first time or again: take even the smallest difference
        // of tempo.
        let first = self.source != TempoSource::Link || self.freewheel;
        let milli = bpm_to_milli(bpm);
        self.follow_tempo(now_us, milli, first);
        self.source = TempoSource::Link;
        self.freewheel = false;

        let reported = (beat.rem_euclid(f64::from(self.beats_per_bar.max(1))) * BEAT as f64) as u64;
        let ahead = self.ahead_in_bar(now_us, reported, bpm, at_us);
        let behind = self.bar() - ahead;
        let quarter = BEAT / 4;
        if ahead <= quarter {
            self.start_slew(ahead as i64);
        } else if behind <= quarter {
            self.start_slew(-(behind as i64));
        } else {
            self.anchor_beat = self.anchor_beat.saturating_add(ahead);
        }
    }

    /// OS2L beat: beat number `pos` of the song fell at `at_us`, at tempo
    /// `bpm`; `change` says the tempo or the phase changed since the last one.
    /// Ignored unless OS2L is chosen; while suspended it only shows the
    /// software is still there.
    ///
    /// The tempo is followed without a phase jump. A phase error up to a
    /// quarter of a beat is corrected by half over the next beat, so that the
    /// jitter of the network barely moves the phase. A larger one is aligned
    /// at once, always forwards, when locking, when the beat changed or when
    /// two beats in a row agree on it: one that arrives late moves nothing.
    pub fn os2l_beat(&mut self, now_us: u64, bpm: f64, pos: i64, change: bool, at_us: u64) {
        if self.selected != SyncSource::Os2l || !bpm.is_finite() {
            return;
        }
        self.last_source_us = now_us;
        if self.held {
            return;
        }
        let first = self.source != TempoSource::Os2l || self.freewheel;
        self.follow_tempo(now_us, bpm_to_milli(bpm), first);
        self.source = TempoSource::Os2l;
        self.freewheel = false;

        let per_bar = i64::from(self.beats_per_bar.max(1));
        let reported = pos.rem_euclid(per_bar).unsigned_abs() * BEAT;
        let ahead = self.ahead_in_bar(now_us, reported, bpm, at_us);
        let bar = self.bar();
        let behind = bar - ahead;
        let quarter = BEAT / 4;
        // The first lock takes the whole error.
        let share = if first { 1 } else { 2 };
        if ahead <= quarter {
            self.suspect = None;
            self.start_slew(ahead as i64 / share);
        } else if behind <= quarter {
            self.suspect = None;
            self.start_slew(-(behind as i64 / share));
        } else {
            let agreed = self.suspect.is_some_and(|last| {
                let apart = (ahead + bar - last) % bar;
                apart.min(bar - apart) <= quarter
            });
            if first || change || agreed {
                self.suspect = None;
                self.anchor_beat = self.anchor_beat.saturating_add(ahead);
            } else {
                self.suspect = Some(ahead);
            }
        }
    }

    /// Takes the tempo of a report; unless locking, only a difference worth
    /// following.
    fn follow_tempo(&mut self, now_us: u64, milli: u32, locking: bool) {
        let milli = if locking || milli.abs_diff(self.bpm_milli) >= REPORT_BPM_STEP_MILLI {
            milli
        } else {
            self.bpm_milli
        };
        self.set_bpm(now_us, milli);
    }

    /// A bar in fixed point.
    fn bar(&self) -> u64 {
        u64::from(self.beats_per_bar.max(1)) * BEAT
    }

    /// How far ahead of the clock, within the bar, a source is now: it was at
    /// `place` of the bar (fixed point) at `at_us`, at tempo `bpm`. Call it
    /// right after the clock was anchored at `now_us`.
    fn ahead_in_bar(&self, now_us: u64, place: u64, bpm: f64, at_us: u64) -> u64 {
        let bar = self.bar();
        let age = u128::from(now_us.saturating_sub(at_us.min(now_us)));
        // The report's tempo, not the possibly kept one, moved its beat.
        let moved = ((age * u128::from(bpm_to_milli(bpm))) << 32) / 60_000_000_000u128;
        let target = ((u128::from(place) + moved) % u128::from(bar)) as u64;
        let local = self.anchor_beat % bar;
        (target + bar - local) % bar
    }

    fn start_slew(&mut self, beats: i64) {
        self.slew = beats;
        self.slew_us = self.beats_to_us(BEAT);
    }

    /// Detects lost sources. Returns true if the status changed.
    pub fn update(&mut self, now_us: u64) -> bool {
        // OS2L reports once a beat: at slow tempos a second is not enough.
        let timeout = if self.source == TempoSource::Os2l {
            SOURCE_TIMEOUT_US.max(self.beats_to_us(BEAT * 5 / 2))
        } else {
            SOURCE_TIMEOUT_US
        };
        if self.source.is_external()
            && !self.freewheel
            && now_us.saturating_sub(self.last_source_us) > timeout
        {
            self.freewheel = true;
            self.pulse_len = 0;
            self.smooth_ubpm = 0;
            self.suspect = None;
            return true;
        }
        false
    }

    pub fn status(&self) -> TempoStatus {
        TempoStatus {
            bpm: self.bpm(),
            source: self.source,
            freewheel: self.freewheel,
            beats_per_bar: self.beats_per_bar,
            sync: self.selected,
            held: self.held,
        }
    }

    /// Restores a persisted status (phase restarts at `now_us`).
    pub fn restore(&mut self, now_us: u64, status: &TempoStatus) {
        self.set_bpm(now_us, bpm_to_milli(status.bpm));
        self.beats_per_bar = status.beats_per_bar.max(1);
        self.selected = status.sync;
        self.held = status.held && status.sync != SyncSource::Tap;
        // A source that is not the chosen one cannot be driving the clock.
        let external = status.source.is_external();
        self.source = if external && (self.held || self.selected.external() != Some(status.source))
        {
            TempoSource::Internal
        } else {
            status.source
        };
        self.freewheel = self.source.is_external();
        self.suspect = None;
        self.last_source_us = now_us;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_next_boundary_is_strictly_after() {
        use super::{next_boundary, BEAT};
        assert_eq!(next_boundary(0, 4 * BEAT), 4 * BEAT);
        assert_eq!(next_boundary(BEAT + BEAT / 3, 4 * BEAT), 4 * BEAT);
        assert_eq!(next_boundary(4 * BEAT, 4 * BEAT), 8 * BEAT);
        assert_eq!(next_boundary(4 * BEAT - 1, 4 * BEAT), 4 * BEAT);
        assert_eq!(next_boundary(5, 0), 6);
        assert_eq!(next_boundary(u64::MAX, 4 * BEAT), u64::MAX);
    }

    use super::*;

    #[test]
    fn exact_beats_at_120() {
        let c = MusicClock::new(120.0);
        assert_eq!(c.beat_at(500_000), BEAT);
        assert_eq!(c.beat_at(1_000_000), 2 * BEAT);
        assert_eq!(c.beats_to_us(BEAT), 500_000);
    }

    #[test]
    fn bpm_change_keeps_phase() {
        let mut c = MusicClock::new(120.0);
        let before = c.beat_at(750_000);
        c.set_bpm(750_000, 90_000);
        assert_eq!(c.beat_at(750_000), before);
        // 90 BPM: one beat lasts 666_666.67 us.
        let after = c.beat_at(750_000 + 666_667);
        assert!(after.abs_diff(before + BEAT) < BEAT / 100_000);
    }

    #[test]
    fn tap_tempo_sets_bpm_and_phase() {
        let mut c = MusicClock::new(90.0);
        for i in 0..4u64 {
            c.tap(1_000_000 + i * 400_000); // 150 BPM
        }
        assert!((c.bpm() - 150.0).abs() < 0.01);
        assert_eq!(c.beat_at(1_000_000 + 3 * 400_000) % BEAT, 0);
        assert_eq!(c.status().source, TempoSource::Tap);
    }

    #[test]
    fn on_grid_rounds_to_the_nearest_beat_or_step() {
        let q = BEAT / 4;
        // Whole beats for times of a beat or longer.
        assert_eq!(on_grid(BEAT * 6 / 10, BEAT), BEAT);
        assert_eq!(on_grid(BEAT * 4 / 10, BEAT), 0);
        assert_eq!(on_grid(BEAT / 2, BEAT), BEAT);
        assert_eq!(on_grid(5 * BEAT + BEAT / 10, 4 * BEAT), 5 * BEAT);
        assert_eq!(on_grid(3 * BEAT, 2 * BEAT), 3 * BEAT);
        // Multiples of a shorter time.
        assert_eq!(on_grid(BEAT * 3 / 10, q), q);
        assert_eq!(on_grid(BEAT * 7 / 10, q), 3 * q);
        // A time of zero leaves the beat alone; the top of the range holds.
        assert_eq!(on_grid(12_345, 0), 12_345);
        assert_eq!(on_grid(u64::MAX, BEAT), u64::MAX);
    }

    /// Pulses at `bpm` from `from_us`, each late or early by up to `jitter_us`
    /// (a fixed pseudo-random sequence). Returns the BPM after each pulse.
    fn jittery(
        c: &mut MusicClock,
        from_us: u64,
        bpm: f64,
        pulses: u64,
        jitter_us: i64,
    ) -> Vec<f64> {
        let period = 60_000_000.0 / (bpm * 24.0);
        let mut seed = 12345_u64;
        (0..pulses)
            .map(|i| {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let r = ((seed >> 33) % (2 * jitter_us as u64 + 1)) as i64 - jitter_us;
                let at = from_us as i64 + (i as f64 * period) as i64 + r;
                c.clock_pulse(at.max(0) as u64);
                c.bpm()
            })
            .collect()
    }

    #[test]
    fn midi_clock_jitter_barely_moves_the_tempo() {
        let mut c = MusicClock::new(100.0);
        c.select(0, SyncSource::MidiClock);
        // 128 BPM with +-3 ms on every pulse (a USB host under load).
        let bpm = jittery(&mut c, 1_000_000, 128.0, 24 * 16, 3000);
        // Once settled (after 4 beats), the tempo stays within 0.15 BPM and
        // moves in few steps (each of at least 0.05 BPM).
        let settled = &bpm[24 * 4..];
        for b in settled {
            assert!((b - 128.0).abs() < 0.15, "{b}");
        }
        let steps = settled.windows(2).filter(|w| w[0] != w[1]).count();
        assert!(steps < 24, "{steps} changes of tempo");
    }

    #[test]
    fn midi_clock_follows_a_change_of_tempo_within_a_few_beats() {
        let mut c = MusicClock::new(100.0);
        c.select(0, SyncSource::MidiClock);
        let bpm = jittery(&mut c, 1_000_000, 120.0, 24 * 8, 1000);
        assert!((bpm[bpm.len() - 1] - 120.0).abs() < 0.2);
        let start = 1_000_000 + 24 * 8 * 60_000_000 / (120 * 24);
        let bpm = jittery(&mut c, start, 140.0, 24 * 8, 1000);
        assert!((bpm[24 * 6] - 140.0).abs() < 0.5, "{}", bpm[24 * 6]);
        assert!((bpm[bpm.len() - 1] - 140.0).abs() < 0.2);
    }

    #[test]
    fn midi_clock_then_freewheel() {
        let mut c = MusicClock::new(100.0);
        c.select(0, SyncSource::MidiClock);
        // 128 BPM: pulse every 60e6 / (128*24) us
        let period = 60_000_000.0 / (128.0 * 24.0);
        for i in 0..48 {
            c.clock_pulse((i as f64 * period) as u64);
        }
        assert!((c.bpm() - 128.0).abs() < 0.2, "{}", c.bpm());
        assert!(!c.update(1_000_000));
        assert!(c.update(3_000_000));
        let s = c.status();
        assert!(s.freewheel);
        assert!((s.bpm - 128.0).abs() < 0.2);
    }
}
