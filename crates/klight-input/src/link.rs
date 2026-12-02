//! Ableton Link driver: while Link is the chosen tempo source it joins the
//! session and reports its tempo and beat to the engine, 50 times a second.
//! With no other peer it reports nothing, so the engine keeps its own tempo.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use klight_link::{LinkError, LinkSession, Snapshot};
use klight_model::{Command, CommandSource, SyncSource};

use crate::manager::{InputHost, LinkStatus};

const PERIOD: Duration = Duration::from_millis(20);
/// A new offset sample this far from the estimate means the estimate is wrong
/// (the machine slept, a clock stepped): take the sample.
const OFFSET_JUMP_US: i64 = 5_000;
/// Share of the difference a new sample moves the estimate by (1/8).
const OFFSET_SMOOTHING: i64 = 8;
/// A sample read over a longer span than this (the thread was preempted) says
/// little about the offset.
const OFFSET_MAX_SPAN_US: u64 = 1_000;

/// What the driver needs of a Link session (replaced in tests).
pub(crate) trait Session {
    fn peers(&self) -> u64;
    fn snapshot(&mut self, quantum: f64) -> Snapshot;
}

impl Session for LinkSession {
    fn peers(&self) -> u64 {
        LinkSession::peers(self)
    }

    fn snapshot(&mut self, quantum: f64) -> Snapshot {
        LinkSession::snapshot(self, quantum)
    }
}

/// Joins the network with a session that starts at `bpm`.
pub(crate) fn open(bpm: f64) -> Result<LinkSession, LinkError> {
    let mut session = LinkSession::new(bpm)?;
    session.set_enabled(true);
    Ok(session)
}

/// What the manager reads about the driver.
#[derive(Default)]
pub(crate) struct LinkShared {
    enabled: AtomicBool,
    peers: AtomicU32,
}

impl LinkShared {
    pub(crate) fn status(&self) -> LinkStatus {
        LinkStatus {
            enabled: self.enabled.load(Ordering::Relaxed),
            peers: self.peers.load(Ordering::Relaxed),
        }
    }

    fn set(&self, enabled: bool, peers: u32) {
        self.enabled.store(enabled, Ordering::Relaxed);
        if self.peers.swap(peers, Ordering::Relaxed) != peers {
            tracing::info!("Ableton Link: {peers} peers");
        }
    }
}

/// Estimate of engine time minus Link time: both clocks are monotonic, with
/// different origins.
#[derive(Debug, Default)]
struct ClockOffset(Option<i64>);

impl ClockOffset {
    /// Takes a Link time read between engine times `before` and `after`, and
    /// returns the engine time it corresponds to.
    fn engine_time(&mut self, before: u64, link_us: i64, after: u64) -> u64 {
        let span = after.saturating_sub(before);
        let middle = i64::try_from(before.saturating_add(span / 2)).unwrap_or(i64::MAX);
        let sample = middle.saturating_sub(link_us);
        let offset = match self.0 {
            None => sample,
            Some(old) if span > OFFSET_MAX_SPAN_US => old,
            Some(old) => {
                let difference = sample.saturating_sub(old);
                if difference.saturating_abs() > OFFSET_JUMP_US {
                    sample
                } else {
                    old.saturating_add(difference / OFFSET_SMOOTHING)
                }
            }
        };
        self.0 = Some(offset);
        u64::try_from(link_us.saturating_add(offset)).unwrap_or(0)
    }
}

pub(crate) struct Driver<S> {
    /// Alive only while Link is chosen.
    session: Option<S>,
    offset: ClockOffset,
}

impl<S: Session> Driver<S> {
    pub(crate) fn new() -> Self {
        Self {
            session: None,
            offset: ClockOffset::default(),
        }
    }

    /// One round: joins or leaves the session as the chosen source says, and
    /// reports it to the engine.
    pub(crate) fn step<H: InputHost + ?Sized>(
        &mut self,
        host: &H,
        shared: &LinkShared,
        open: impl FnOnce(f64) -> Result<S, LinkError>,
    ) -> Result<(), LinkError> {
        let runtime = host.runtime();
        let tempo = &runtime.state.tempo;
        if tempo.sync != SyncSource::Link {
            self.session = None;
            shared.set(false, 0);
            return Ok(());
        }
        let session = match &mut self.session {
            Some(s) => s,
            // Started at the tempo showing now, which others adopt only if
            // KLight is the first of the session.
            None => self.session.insert(open(tempo.bpm)?),
        };
        let peers = session.peers();
        shared.set(true, u32::try_from(peers).unwrap_or(u32::MAX));
        if peers == 0 {
            return Ok(());
        }
        let before = host.now_us();
        let snapshot = session.snapshot(f64::from(tempo.beats_per_bar.max(1)));
        let after = host.now_us();
        let at_us = self.offset.engine_time(before, snapshot.at_us, after);
        host.submit(
            CommandSource::TimeSource {
                name: "link".into(),
            },
            Command::LinkTempo {
                bpm: snapshot.bpm,
                beat: snapshot.beat,
                at_us,
            },
        );
        Ok(())
    }
}

pub(crate) fn link_loop<H: InputHost + ?Sized>(host: &H, shared: &LinkShared, stop: &AtomicBool) {
    let mut driver = Driver::<LinkSession>::new();
    while !stop.load(Ordering::Relaxed) {
        let wait = match driver.step(host, shared, open) {
            Ok(()) => PERIOD,
            Err(e) => {
                tracing::error!("{e}; trying again");
                Duration::from_secs(1)
            }
        };
        std::thread::sleep(wait);
    }
    shared.set(false, 0);
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU64;
    use std::sync::{Arc, Mutex};

    use klight_model::{ClientId, RuntimeSnapshot, Show, WidgetId};

    use super::*;

    struct Host {
        runtime: Mutex<RuntimeSnapshot>,
        now: AtomicU64,
        sent: Mutex<Vec<Command>>,
    }

    impl Host {
        fn new(sync: SyncSource) -> Self {
            let mut runtime = RuntimeSnapshot::default();
            runtime.state.tempo.bpm = 126.0;
            runtime.state.tempo.beats_per_bar = 4;
            runtime.state.tempo.sync = sync;
            Self {
                runtime: Mutex::new(runtime),
                now: AtomicU64::new(1_000_000),
                sent: Mutex::new(Vec::new()),
            }
        }

        fn sent(&self) -> Vec<Command> {
            std::mem::take(&mut self.sent.lock().unwrap())
        }
    }

    impl InputHost for Host {
        fn show(&self) -> Arc<Show> {
            Arc::new(Show::new("t"))
        }
        fn runtime(&self) -> Arc<RuntimeSnapshot> {
            Arc::new(self.runtime.lock().unwrap().clone())
        }
        fn submit(&self, _: CommandSource, command: Command) {
            self.sent.lock().unwrap().push(command);
        }
        fn now_us(&self) -> u64 {
            self.now.load(Ordering::SeqCst)
        }
        fn beat(&self) -> f64 {
            0.0
        }
        fn fader_levels(&self) -> Vec<(WidgetId, f32)> {
            Vec::new()
        }
        fn send_bridge(&self, _: ClientId, _: &str, _: Vec<u8>) {}
    }

    struct Fake {
        peers: u64,
        started_at: f64,
    }

    impl Session for Fake {
        fn peers(&self) -> u64 {
            self.peers
        }
        fn snapshot(&mut self, quantum: f64) -> Snapshot {
            assert_eq!(quantum, 4.0);
            Snapshot {
                bpm: 140.0,
                beat: 7.5,
                at_us: 50_000_000,
            }
        }
    }

    #[test]
    fn the_session_exists_only_while_link_is_chosen() {
        let host = Host::new(SyncSource::Tap);
        let shared = LinkShared::default();
        let mut driver = Driver::<Fake>::new();
        driver
            .step(&host, &shared, |_| panic!("not chosen"))
            .unwrap();
        assert_eq!(shared.status(), LinkStatus::default());
        host.runtime.lock().unwrap().state.tempo.sync = SyncSource::Link;
        driver
            .step(&host, &shared, |bpm| {
                Ok(Fake {
                    peers: 0,
                    started_at: bpm,
                })
            })
            .unwrap();
        assert_eq!(driver.session.as_ref().unwrap().started_at, 126.0);
        assert_eq!(
            shared.status(),
            LinkStatus {
                enabled: true,
                peers: 0
            }
        );
        // Alone in the session: nothing to report.
        assert!(host.sent().is_empty());
        host.runtime.lock().unwrap().state.tempo.sync = SyncSource::MidiClock;
        driver
            .step(&host, &shared, |_| panic!("not chosen"))
            .unwrap();
        assert!(driver.session.is_none());
        assert_eq!(shared.status(), LinkStatus::default());
    }

    #[test]
    fn a_session_with_peers_is_reported_in_engine_time() {
        let host = Host::new(SyncSource::Link);
        let shared = LinkShared::default();
        let mut driver = Driver::<Fake>::new();
        driver
            .step(&host, &shared, |bpm| {
                Ok(Fake {
                    peers: 2,
                    started_at: bpm,
                })
            })
            .unwrap();
        assert_eq!(
            host.sent(),
            vec![Command::LinkTempo {
                bpm: 140.0,
                beat: 7.5,
                at_us: 1_000_000,
            }]
        );
        assert_eq!(shared.status().peers, 2);
    }

    #[test]
    fn the_clock_offset_is_smoothed_and_jumps_when_far_off() {
        let mut offset = ClockOffset::default();
        // Engine = Link + 1000.
        assert_eq!(offset.engine_time(11_000, 10_000, 11_000), 11_000);
        // 800 us of noise move the estimate by an eighth.
        assert_eq!(offset.engine_time(21_800, 20_000, 21_800), 21_100);
        // A preempted read changes nothing.
        assert_eq!(offset.engine_time(31_000, 30_000, 39_000), 31_100);
        // Far off: taken at once.
        assert_eq!(offset.engine_time(1_040_000, 40_000, 1_040_000), 1_040_000);
    }
}
