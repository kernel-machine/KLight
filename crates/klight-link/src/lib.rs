//! Ableton Link: follows the tempo and beat phase of the session on the local
//! network (SPEC §8.4). Receive only: the wrapper cannot change the tempo of a
//! session; it only gives the tempo a session starts with, if kLight is the
//! one starting it.
//!
//! A crash inside the C++ library takes the whole process down (no panic
//! handler can catch it); the supervisor restarts the engine.

#[allow(unsafe_code)]
mod ffi;

pub use ffi::LinkSession;

/// Where a Link session is, at one instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snapshot {
    pub bpm: f64,
    /// Beat position at `at_us`; its place within the quantum is shared by
    /// every peer.
    pub beat: f64,
    /// Link clock time of the snapshot, in microseconds.
    pub at_us: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    #[error("Ableton Link could not be started")]
    Create,
}
