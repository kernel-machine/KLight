//! The wrapper against the real library.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use klight_link::LinkSession;

#[test]
fn a_session_alone_keeps_its_tempo_and_its_beat_moves_on() {
    let mut link = LinkSession::new(133.0).unwrap();
    assert!(!link.is_enabled());
    assert_eq!(link.peers(), 0);
    let a = link.snapshot(4.0);
    assert!((a.bpm - 133.0).abs() < 0.001, "{}", a.bpm);
    std::thread::sleep(Duration::from_millis(50));
    let b = link.snapshot(4.0);
    assert!(b.at_us > a.at_us);
    let expected = (b.at_us - a.at_us) as f64 * 133.0 / 60e6;
    assert!((b.beat - a.beat - expected).abs() < 0.001);
}

#[test]
fn it_can_be_switched_on_and_off() {
    let mut link = LinkSession::new(120.0).unwrap();
    link.set_enabled(true);
    assert!(link.is_enabled());
    link.set_enabled(false);
    assert!(!link.is_enabled());
}

/// Needs multicast on the loopback or a network: run by hand with
/// `cargo test -p klight-link -- --ignored`.
#[test]
#[ignore]
fn two_sessions_find_each_other_and_share_the_tempo() {
    let mut first = LinkSession::new(140.0).unwrap();
    first.set_enabled(true);
    let mut second = LinkSession::new(90.0).unwrap();
    second.set_enabled(true);
    let start = Instant::now();
    while (first.peers() == 0 || second.peers() == 0) && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(first.peers() >= 1 && second.peers() >= 1, "no peer found");
    // The tempo settles shortly after discovery.
    std::thread::sleep(Duration::from_secs(1));
    let (a, b) = (first.snapshot(4.0), second.snapshot(4.0));
    assert!((a.bpm - b.bpm).abs() < 0.001, "{} {}", a.bpm, b.bpm);
}
