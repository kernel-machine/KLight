//! The only `unsafe` code of the crate: hand-written declarations of the few
//! `abl_link` functions used, and the owner of the objects they create.
//!
//! The declarations must match `extensions/abl_link/include/abl_link.h` of
//! the Link submodule: check them when moving it to another release.

use crate::{LinkError, Snapshot};

/// `struct abl_link`.
#[repr(C)]
#[derive(Clone, Copy)]
struct AblLink {
    implementation: *mut core::ffi::c_void,
}

/// `abl_link_session_state`.
#[repr(C)]
#[derive(Clone, Copy)]
struct AblSessionState {
    implementation: *mut core::ffi::c_void,
}

// SAFETY (declarations): signatures copied from `abl_link.h`.
unsafe extern "C" {
    fn abl_link_create(bpm: f64) -> AblLink;
    fn abl_link_destroy(link: AblLink);
    fn abl_link_is_enabled(link: AblLink) -> bool;
    fn abl_link_enable(link: AblLink, enable: bool);
    fn abl_link_num_peers(link: AblLink) -> u64;
    fn abl_link_clock_micros(link: AblLink) -> i64;
    fn abl_link_create_session_state() -> AblSessionState;
    fn abl_link_destroy_session_state(state: AblSessionState);
    fn abl_link_capture_app_session_state(link: AblLink, state: AblSessionState);
    fn abl_link_tempo(state: AblSessionState) -> f64;
    fn abl_link_beat_at_time(state: AblSessionState, time: i64, quantum: f64) -> f64;
}

/// A Link instance. It talks to the network only while enabled; dropping it
/// leaves the session.
pub struct LinkSession {
    link: AblLink,
    /// Reused by every snapshot.
    state: AblSessionState,
}

// SAFETY: the two pointers are owned by this value alone, and the functions
// used here may be called from any thread that is not an audio callback (Link's
// "application thread" functions are thread-safe).
unsafe impl Send for LinkSession {}

impl LinkSession {
    /// A disabled instance. `bpm` is the tempo of the session if this instance
    /// is the one that starts it; a session joined keeps its own.
    pub fn new(bpm: f64) -> Result<Self, LinkError> {
        // SAFETY: no preconditions. A C++ exception here (out of memory)
        // aborts the process.
        let link = unsafe { abl_link_create(bpm) };
        if link.implementation.is_null() {
            return Err(LinkError::Create);
        }
        // SAFETY: no preconditions.
        let state = unsafe { abl_link_create_session_state() };
        if state.implementation.is_null() {
            // SAFETY: created above, not used again.
            unsafe { abl_link_destroy(link) };
            return Err(LinkError::Create);
        }
        Ok(Self { link, state })
    }

    /// Joins or leaves the network.
    pub fn set_enabled(&mut self, enabled: bool) {
        // SAFETY: `self.link` is alive until drop.
        unsafe { abl_link_enable(self.link, enabled) }
    }

    pub fn is_enabled(&self) -> bool {
        // SAFETY: `self.link` is alive until drop.
        unsafe { abl_link_is_enabled(self.link) }
    }

    /// Other participants in the session.
    pub fn peers(&self) -> u64 {
        // SAFETY: `self.link` is alive until drop.
        unsafe { abl_link_num_peers(self.link) }
    }

    /// The Link clock now, in microseconds.
    pub fn clock_us(&self) -> i64 {
        // SAFETY: `self.link` is alive until drop.
        unsafe { abl_link_clock_micros(self.link) }
    }

    /// The session now, with beats counted in cycles of `quantum` beats.
    pub fn snapshot(&mut self, quantum: f64) -> Snapshot {
        let at_us = self.clock_us();
        // SAFETY: both objects are alive until drop, and `&mut self` makes
        // this the only user of the session state.
        unsafe {
            abl_link_capture_app_session_state(self.link, self.state);
            Snapshot {
                bpm: abl_link_tempo(self.state),
                beat: abl_link_beat_at_time(self.state, at_us, quantum),
                at_us,
            }
        }
    }
}

impl Drop for LinkSession {
    fn drop(&mut self) {
        // SAFETY: both were created in `new` and are destroyed only here. The
        // state goes first; disabling first stops the network threads.
        unsafe {
            abl_link_enable(self.link, false);
            abl_link_destroy_session_state(self.state);
            abl_link_destroy(self.link);
        }
    }
}
