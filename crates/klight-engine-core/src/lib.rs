//! KLight engine core: compilation of the show, layers, HTP/LTP merge,
//! fades, chasers, cue lists, effects and the musical clock.
//!
//! No I/O. Time is injected through [`clock::Clock`]; given the same show,
//! the same commands and the same clock, the output is bit-for-bit identical.

pub mod clock;
pub mod compile;
pub mod console_edit;
pub mod effects;
pub mod engine;
pub mod faders;
pub mod frame;
pub mod live;
pub mod music;
pub mod playback;
pub mod preview;
pub mod raw;
pub mod runner;
pub mod sandbox;
pub mod scene_edit;
pub mod shared;
pub mod shuffle;
pub mod stats;

pub use clock::{Clock, MonotonicClock, VirtualClock};
pub use engine::{Engine, EngineConfig, PREVIEW_HOLD_US};
pub use frame::{DmxFrame, FrameSlot};
pub use runner::{
    LoopHooks, MirrorMsg, ProbeDelta, TapCopy, TapRequest, ThreadProbe, ThreadSample, TickLoop,
    TickTiming, TimingHook,
};
pub use sandbox::{Frozen, Sandbox};
pub use shared::{EngineShared, FaderMeter, TickStatsSnapshot, UniverseOutput};
