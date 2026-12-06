//! State shared between the tick loop and the rest of the process. Readers
//! (API server, drivers, autosave) only ever see immutable snapshots or
//! lock-free slots: they can never block the tick loop.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

use arc_swap::ArcSwap;
use klight_model::{RuntimeSnapshot, Show, UniverseId, WidgetId};

use crate::frame::FrameSlot;

#[derive(Debug, Clone)]
pub struct UniverseOutput {
    pub id: UniverseId,
    pub slot: Arc<FrameSlot>,
}

/// What a channel fader that is not taken would have to catch: the value the
/// layers below give its (first) channel, 0..=1. Updated every tick.
#[derive(Debug)]
pub struct FaderMeter {
    pub widget: WidgetId,
    /// `f32` bits.
    level: AtomicU32,
}

impl FaderMeter {
    pub fn new(widget: WidgetId, level: f32) -> Self {
        Self {
            widget,
            level: AtomicU32::new(level.to_bits()),
        }
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    pub fn set(&self, level: f32) {
        self.level.store(level.to_bits(), Ordering::Relaxed);
    }
}

/// Tick timing statistics, in microseconds (lock-free).
#[derive(Debug, Default)]
pub struct TickStats {
    /// Ticks that did their work (a panicking tick is not counted).
    pub ticks: AtomicU64,
    pub jitter_min_us: AtomicU32,
    pub jitter_avg_us: AtomicU32,
    pub jitter_max_us: AtomicU32,
    pub jitter_p99_us: AtomicU32,
    /// Duration of the last tick's work.
    pub work_us: AtomicU32,
    pub overruns: AtomicU64,
    /// Commands dropped because the per-tick limit was reached (deferred, not lost).
    pub deferred_commands: AtomicU64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TickStatsSnapshot {
    pub ticks: u64,
    pub jitter_min_us: u32,
    pub jitter_avg_us: u32,
    pub jitter_max_us: u32,
    pub jitter_p99_us: u32,
    pub work_us: u32,
    pub overruns: u64,
}

impl TickStats {
    pub fn snapshot(&self) -> TickStatsSnapshot {
        TickStatsSnapshot {
            ticks: self.ticks.load(Ordering::Relaxed),
            jitter_min_us: self.jitter_min_us.load(Ordering::Relaxed),
            jitter_avg_us: self.jitter_avg_us.load(Ordering::Relaxed),
            jitter_max_us: self.jitter_max_us.load(Ordering::Relaxed),
            jitter_p99_us: self.jitter_p99_us.load(Ordering::Relaxed),
            work_us: self.work_us.load(Ordering::Relaxed),
            overruns: self.overruns.load(Ordering::Relaxed),
        }
    }
}

#[derive(Debug)]
pub struct EngineShared {
    pub show: ArcSwap<Show>,
    pub snapshot: ArcSwap<RuntimeSnapshot>,
    pub outputs: ArcSwap<Vec<UniverseOutput>>,
    pub stats: TickStats,
    /// Current beat position (32.32 fixed point).
    pub beat: AtomicU64,
    /// Increments every time the show changes.
    pub show_seq: AtomicU64,
    /// One per channel fader of the console.
    pub faders: ArcSwap<Vec<FaderMeter>>,
}

impl EngineShared {
    pub fn new(show: Arc<Show>) -> Self {
        Self {
            show: ArcSwap::new(show),
            snapshot: ArcSwap::from_pointee(RuntimeSnapshot::default()),
            outputs: ArcSwap::from_pointee(Vec::new()),
            stats: TickStats::default(),
            beat: AtomicU64::new(0),
            show_seq: AtomicU64::new(0),
            faders: ArcSwap::from_pointee(Vec::new()),
        }
    }

    pub fn fader_levels(&self) -> Vec<(WidgetId, f32)> {
        self.faders
            .load()
            .iter()
            .map(|f| (f.widget, f.level()))
            .collect()
    }

    pub fn output(&self, id: UniverseId) -> Option<Arc<FrameSlot>> {
        self.outputs
            .load()
            .iter()
            .find(|u| u.id == id)
            .map(|u| u.slot.clone())
    }
}
