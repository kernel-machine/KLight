//! The node scanner finds nodes that answer its poll, and forgets garbage.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use klight_io::{NodeDiscovery, NodeScanner};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn reply(ip: [u8; 4]) -> Vec<u8> {
    let mut r = vec![0u8; 239];
    r[..8].copy_from_slice(b"Art-Net\0");
    r[8..10].copy_from_slice(&[0x00, 0x21]);
    r[10..14].copy_from_slice(&ip);
    r[26..26 + 6].copy_from_slice(b"Dimmer");
    r[173] = 1;
    r[174] = 0x80;
    r[190] = 0x02;
    r
}

#[test]
fn a_node_that_answers_the_poll_is_listed() {
    // A node: waits for an ArtPoll and answers to whoever sent it.
    let node = UdpSocket::bind("127.0.0.1:0").unwrap();
    node.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let node_addr: SocketAddr = node.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let mut buf = [0u8; 64];
        let (n, from) = node.recv_from(&mut buf).unwrap();
        assert_eq!(&buf[..8], b"Art-Net\0");
        assert_eq!(&buf[8..10], &[0x00, 0x20], "an ArtPoll");
        assert!(n >= 14);
        // Garbage first: it must not become a node.
        node.send_to(b"not art-net", from).unwrap();
        node.send_to(&reply([10, 1, 2, 3]), from).unwrap();
    });

    let scanner = NodeScanner::start_on(
        "127.0.0.1:0".parse().unwrap(),
        node_addr,
        Duration::from_secs(60),
    )
    .unwrap();
    let start = Instant::now();
    let nodes = loop {
        let nodes = scanner.nodes();
        if !nodes.is_empty() {
            break nodes;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "no node found");
        std::thread::sleep(Duration::from_millis(20));
    };
    handle.join().unwrap();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].ip.to_string(), "10.1.2.3");
    assert_eq!(nodes[0].short_name, "Dimmer");
    assert_eq!(nodes[0].output_universes, vec![2]);
}

/// A free UDP port on the loopback.
fn free_port() -> SocketAddr {
    UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

#[test]
fn an_idle_scanner_releases_its_port() {
    let port = free_port();
    let poll = free_port();
    let scanner = NodeScanner::start_on(port, poll, Duration::from_millis(200)).unwrap();
    assert!(UdpSocket::bind(port).is_err(), "held while scanning");
    let start = Instant::now();
    while scanner.is_running() {
        assert!(start.elapsed() < Duration::from_secs(5), "never stopped");
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(scanner);
    assert!(UdpSocket::bind(port).is_ok(), "released when idle");
}

#[test]
fn asking_keeps_the_scanner_running() {
    let scanner =
        NodeScanner::start_on(free_port(), free_port(), Duration::from_millis(300)).unwrap();
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(100));
        scanner.nodes();
    }
    assert!(scanner.is_running());
}

#[test]
fn discovery_starts_the_scanner_on_demand_and_again_after_idle() {
    let started = Arc::new(AtomicUsize::new(0));
    let counter = started.clone();
    let discovery = NodeDiscovery::with(move || {
        counter.fetch_add(1, Ordering::SeqCst);
        NodeScanner::start_on(free_port(), free_port(), Duration::from_millis(200))
    });
    assert_eq!(started.load(Ordering::SeqCst), 0, "nothing until asked");
    discovery.nodes();
    discovery.nodes();
    assert_eq!(started.load(Ordering::SeqCst), 1);
    std::thread::sleep(Duration::from_millis(600));
    discovery.nodes();
    assert_eq!(started.load(Ordering::SeqCst), 2, "restarted after idle");
}
