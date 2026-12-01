//! Art-Net output (SPEC §9.4): `ArtDmx` frames over UDP, and discovery of the
//! nodes on the network with `ArtPoll` / `ArtPollReply`.
//!
//! Limitation: `ArtDmx` leaves from an ephemeral source port, not from 6454
//! as the specification suggests. The discovery scanner owns 6454 while it
//! runs (it must receive the replies) and a second socket cannot share it
//! without stealing unicast traffic from other programs. A node or firewall
//! that filters on the source port will not see the frames.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::driver::{DriverError, DriverState, DriverStatus, OutputDriver};

pub use klight_model::artnet::{default_port_address, MAX_PORT_ADDRESS, PORT};
const ID: [u8; 8] = *b"Art-Net\0";
const OP_POLL: u16 = 0x2000;
const OP_POLL_REPLY: u16 = 0x2100;
const OP_DMX: u16 = 0x5000;
/// Art-Net protocol revision 14.
const PROTOCOL_VERSION: u16 = 14;
/// Size of an `ArtDmx` packet carrying a full universe.
pub const DMX_PACKET_LEN: usize = 18 + 512;
/// Size of an `ArtPoll` packet.
pub const POLL_PACKET_LEN: usize = 14;
/// Shortest `ArtPollReply` that holds everything this module reads.
const REPLY_MIN_LEN: usize = 201;

/// Encodes a full universe as `ArtDmx`. `sequence` 0 means "not numbered";
/// [`next_sequence`] never yields it.
pub fn encode_dmx(
    sequence: u8,
    port_address: u16,
    universe: &[u8; 512],
    out: &mut [u8; DMX_PACKET_LEN],
) {
    let [op_lo, op_hi] = OP_DMX.to_le_bytes();
    let [ver_hi, ver_lo] = PROTOCOL_VERSION.to_be_bytes();
    let [net, sub_uni] = port_address.min(MAX_PORT_ADDRESS).to_be_bytes();
    let [len_hi, len_lo] = 512u16.to_be_bytes();
    let (header, data) = out.split_at_mut(18);
    header.copy_from_slice(&[
        ID[0], ID[1], ID[2], ID[3], ID[4], ID[5], ID[6], ID[7], op_lo, op_hi, ver_hi, ver_lo,
        sequence, 0, sub_uni, net, len_hi, len_lo,
    ]);
    data.copy_from_slice(universe);
}

/// Sequence numbers go 1..=255 and wrap to 1: 0 would disable the check that
/// lets a node drop frames that arrive out of order.
pub fn next_sequence(sequence: u8) -> u8 {
    if sequence == u8::MAX {
        1
    } else {
        sequence + 1
    }
}

/// `ArtPoll`: asks every node to describe itself.
pub fn encode_poll() -> [u8; POLL_PACKET_LEN] {
    let [op_lo, op_hi] = OP_POLL.to_le_bytes();
    let [ver_hi, ver_lo] = PROTOCOL_VERSION.to_be_bytes();
    [
        ID[0], ID[1], ID[2], ID[3], ID[4], ID[5], ID[6], ID[7], op_lo, op_hi, ver_hi, ver_lo,
        // TalkToMe: nothing special, replies only to polls. Priority: low.
        0, 0x10,
    ]
}

/// A node that answered an `ArtPoll`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ArtNetNode {
    pub ip: Ipv4Addr,
    pub short_name: String,
    pub long_name: String,
    /// Net (7 bits) and sub-net (4 bits) the node's ports live in.
    pub net: u8,
    pub sub_net: u8,
    /// Port-addresses (15 bits) the node outputs, one per output port.
    pub output_universes: Vec<u16>,
    /// Port-addresses the node reads, one per input port.
    pub input_universes: Vec<u16>,
    /// Style code of the node (0 is a node, 1 a controller, ...).
    pub style: u8,
    /// Art-Net 4 nodes with more than 4 ports send one reply per group of 4,
    /// told apart by this index (0 and 1 are both the first group).
    #[serde(skip)]
    pub bind_index: u8,
}

fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(bytes.get(..end).unwrap_or_default())
        .trim()
        .to_owned()
}

/// Parses an `ArtPollReply`. `from` is where the datagram came from, used when
/// the node does not state its own address. Anything else returns `None`.
pub fn parse_poll_reply(packet: &[u8], from: Ipv4Addr) -> Option<ArtNetNode> {
    if packet.len() < REPLY_MIN_LEN || packet.get(..8)? != ID {
        return None;
    }
    if u16::from_le_bytes([*packet.get(8)?, *packet.get(9)?]) != OP_POLL_REPLY {
        return None;
    }
    let stated = Ipv4Addr::new(
        *packet.get(10)?,
        *packet.get(11)?,
        *packet.get(12)?,
        *packet.get(13)?,
    );
    let ip = if stated.is_unspecified() {
        from
    } else {
        stated
    };
    let net = *packet.get(18)? & 0x7F;
    let sub_net = *packet.get(19)? & 0x0F;
    let ports = usize::from(*packet.get(173)?).min(4);
    let base = (u16::from(net) << 8) | (u16::from(sub_net) << 4);
    let mut output_universes = Vec::new();
    let mut input_universes = Vec::new();
    for p in 0..ports {
        let kind = *packet.get(174 + p)?;
        // Bit 7: the port can output DMX from the network; bit 6: it reads.
        if kind & 0x80 != 0 {
            output_universes.push(base | u16::from(*packet.get(190 + p)? & 0x0F));
        }
        if kind & 0x40 != 0 {
            input_universes.push(base | u16::from(*packet.get(186 + p)? & 0x0F));
        }
    }
    Some(ArtNetNode {
        ip,
        short_name: text(packet.get(26..44)?),
        long_name: text(packet.get(44..108)?),
        net,
        sub_net,
        output_universes,
        input_universes,
        style: *packet.get(200)?,
        // BindIndex is byte 211 (byte 212 is Status2).
        bind_index: packet.get(211).copied().unwrap_or(0),
    })
}

/// Name prefixes of virtual interfaces that never lead to a lighting rig:
/// containers, virtual machines and VPNs.
const VIRTUAL_INTERFACES: [&str; 13] = [
    "docker",
    "br-",
    "veth",
    "virbr",
    "vmnet",
    "vboxnet",
    "lxc",
    "lxd",
    "tun",
    "tap",
    "wg",
    "tailscale",
    "zt",
];

/// Whether a broadcast should leave through this interface: not the
/// loopback, not a point-to-point link, not a known virtual interface.
pub fn broadcasts_on(name: &str, is_loopback: bool, is_p2p: bool) -> bool {
    !is_loopback && !is_p2p && !VIRTUAL_INTERFACES.iter().any(|p| name.starts_with(p))
}

/// The destinations a datagram for `target` must go to. A broadcast leaves
/// through one interface only (usually the one on the default route), so it
/// is replaced by the directed broadcast of every IPv4 interface that is up
/// and may reach a rig (see [`broadcasts_on`]). Anything else is sent as it
/// is.
pub fn destinations(target: SocketAddr) -> Vec<SocketAddr> {
    let SocketAddr::V4(t) = target else {
        return vec![target];
    };
    if *t.ip() != Ipv4Addr::BROADCAST {
        return vec![target];
    }
    // Every universe and the scanner come here every few seconds: a failure
    // is logged as a warning once, then at debug level until it goes away.
    static LISTING_FAILED: AtomicBool = AtomicBool::new(false);
    let interfaces = match if_addrs::get_if_addrs() {
        Ok(list) => {
            LISTING_FAILED.store(false, Ordering::Relaxed);
            list
        }
        Err(e) => {
            if LISTING_FAILED.swap(true, Ordering::Relaxed) {
                tracing::debug!("cannot list the network interfaces ({e})");
            } else {
                tracing::warn!(
                    "cannot list the network interfaces ({e}): broadcasting on the default one"
                );
            }
            Vec::new()
        }
    };
    let mut list: Vec<SocketAddr> = interfaces
        .into_iter()
        .filter(|i| broadcasts_on(&i.name, i.is_loopback(), i.is_p2p()))
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(v4) => v4.broadcast,
            if_addrs::IfAddr::V6(_) => None,
        })
        .map(|ip| SocketAddr::V4(SocketAddrV4::new(ip, t.port())))
        .collect();
    list.sort();
    list.dedup();
    if list.is_empty() {
        list.push(target);
    }
    list
}

/// Sends to every destination. Succeeds if at least one took the datagram
/// (an interface can be down while the others work); otherwise returns the
/// last error.
fn send_all(socket: &UdpSocket, data: &[u8], to: &[SocketAddr]) -> std::io::Result<usize> {
    let mut result = Err(std::io::Error::from(std::io::ErrorKind::AddrNotAvailable));
    for t in to {
        match socket.send_to(data, t) {
            Ok(n) => result = Ok(n),
            Err(e) if result.is_err() => result = Err(e),
            Err(_) => {}
        }
    }
    result
}

fn io_err(e: impl std::fmt::Display) -> DriverError {
    DriverError::Io(e.to_string())
}

/// How long the interface list used for a broadcast is trusted.
const DESTINATIONS_TTL: Duration = Duration::from_secs(5);

/// One Art-Net universe sent to a node, or broadcast.
pub struct ArtNetOutput {
    target: SocketAddr,
    /// Where frames really go (see [`destinations`]), refreshed from time to
    /// time because interfaces come and go.
    to: Vec<SocketAddr>,
    to_at: Option<Instant>,
    port_address: u16,
    socket: Option<UdpSocket>,
    sequence: u8,
    packet: [u8; DMX_PACKET_LEN],
}

impl ArtNetOutput {
    /// `address` is where the node listens (`None`: broadcast on the Art-Net
    /// port) and `port_address` the 15-bit universe the frames are addressed to.
    pub fn new(address: Option<SocketAddr>, port_address: u16) -> Self {
        Self {
            target: address.unwrap_or(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, PORT))),
            to: Vec::new(),
            to_at: None,
            port_address: port_address.min(MAX_PORT_ADDRESS),
            socket: None,
            sequence: 0,
            packet: [0; DMX_PACKET_LEN],
        }
    }

    /// See [`klight_model::artnet::parse_address`].
    pub fn parse_address(address: Option<&str>) -> Result<Option<SocketAddr>, DriverError> {
        klight_model::artnet::parse_address(address)
            .map(|a| a.map(SocketAddr::V4))
            .map_err(DriverError::Config)
    }
}

impl OutputDriver for ArtNetOutput {
    fn open(&mut self) -> Result<(), DriverError> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(io_err)?;
        socket.set_broadcast(true).map_err(io_err)?;
        socket
            .set_write_timeout(Some(Duration::from_millis(50)))
            .map_err(io_err)?;
        self.socket = Some(socket);
        self.sequence = 0;
        self.to = destinations(self.target);
        self.to_at = Some(Instant::now());
        Ok(())
    }

    fn send_frame(&mut self, universe: &[u8; 512]) -> Result<(), DriverError> {
        let socket = self.socket.as_ref().ok_or(DriverError::NotOpen)?;
        if self.to_at.is_none_or(|t| t.elapsed() >= DESTINATIONS_TTL) {
            self.to = destinations(self.target);
            self.to_at = Some(Instant::now());
        }
        self.sequence = next_sequence(self.sequence);
        encode_dmx(self.sequence, self.port_address, universe, &mut self.packet);
        let sent = send_all(socket, &self.packet, &self.to).map_err(io_err)?;
        if sent == DMX_PACKET_LEN {
            Ok(())
        } else {
            Err(DriverError::PartialWrite {
                written: sent,
                expected: DMX_PACKET_LEN,
            })
        }
    }

    fn close(&mut self) {
        self.socket = None;
    }

    fn status(&self) -> DriverStatus {
        DriverStatus {
            state: if self.socket.is_some() {
                DriverState::Ok
            } else {
                DriverState::Disconnected
            },
            port: Some(self.target.to_string()),
            serial_number: None,
            // The node holds the last frame it got, but a network can lose
            // packets: frames are repeated at the DMX rate.
            hardware_buffer: false,
            timing: None,
        }
    }
}

/// How often the network is polled.
const POLL_EVERY: Duration = Duration::from_secs(3);
/// A node that has not answered for this long is gone.
const NODE_TTL: Duration = Duration::from_secs(10);

struct Seen {
    /// One entry per reply source: an Art-Net 4 node with more than 4 ports
    /// answers once per bind index from the same address.
    nodes: BTreeMap<(Ipv4Addr, u8), (ArtNetNode, Instant)>,
    /// When the node list was last asked for.
    asked: Instant,
}

impl Seen {
    fn new() -> Self {
        Self {
            nodes: BTreeMap::new(),
            asked: Instant::now(),
        }
    }

    fn record(&mut self, node: ArtNetNode, at: Instant) {
        self.nodes.insert((node.ip, node.bind_index), (node, at));
    }

    /// The nodes that answered lately, ordered by address; replies of the
    /// same node are merged into one entry with all its universes.
    fn current(&mut self, now: Instant) -> Vec<ArtNetNode> {
        self.nodes
            .retain(|_, (_, at)| now.duration_since(*at) < NODE_TTL);
        let mut merged: Vec<ArtNetNode> = Vec::new();
        for (node, _) in self.nodes.values() {
            match merged.last_mut() {
                Some(m) if m.ip == node.ip => {
                    m.output_universes.extend_from_slice(&node.output_universes);
                    m.input_universes.extend_from_slice(&node.input_universes);
                }
                _ => merged.push(node.clone()),
            }
        }
        for m in &mut merged {
            m.output_universes.sort_unstable();
            m.output_universes.dedup();
            m.input_universes.sort_unstable();
            m.input_universes.dedup();
        }
        merged
    }
}

/// Takes the lock even if a thread panicked while holding it: the data is
/// a plain map, still usable.
fn lock(seen: &Mutex<Seen>) -> std::sync::MutexGuard<'_, Seen> {
    seen.lock().unwrap_or_else(|poisoned| {
        tracing::warn!("Art-Net node list was poisoned by a panic: recovered");
        poisoned.into_inner()
    })
}

/// A scanner nobody asks for nodes stops after this long, freeing the port.
pub const SCAN_IDLE: Duration = Duration::from_secs(30);

/// Looks for Art-Net nodes in the background while someone asks for them:
/// after `idle` without a call to [`Self::nodes`] the thread ends and the
/// port is released. Dropping it stops the thread too.
pub struct NodeScanner {
    seen: Arc<Mutex<Seen>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl NodeScanner {
    /// Listens on the Art-Net port and polls the network (broadcast on every
    /// interface) every few seconds. Replies go to port 6454, which the
    /// scanner takes exclusively while it runs: sharing it would make the
    /// kernel hand it datagrams meant for other Art-Net software on this
    /// machine. If another program already holds the port the scanner falls
    /// back to an ephemeral one (nodes that reply to the sender's port still
    /// answer) and the conflict is logged.
    pub fn start(idle: Duration) -> std::io::Result<Self> {
        let poll = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, PORT));
        let art_net = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT));
        match Self::start_on(art_net, poll, idle) {
            Err(e) if port_taken(&e) => {
                tracing::warn!(
                    "cannot take Art-Net port {PORT} ({e}), probably held by another \
                     program: node discovery will only see nodes that reply to the \
                     sender's port"
                );
                Self::start_on(
                    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)),
                    poll,
                    idle,
                )
            }
            other => other,
        }
    }

    /// Like [`Self::start`] with the address to bind and the one to poll
    /// (tests use the loopback and a free port). The port is not shared.
    pub fn start_on(bind: SocketAddr, poll: SocketAddr, idle: Duration) -> std::io::Result<Self> {
        let socket = UdpSocket::bind(bind)?;
        socket.set_broadcast(true)?;
        socket.set_read_timeout(Some(Duration::from_millis(100)))?;
        let seen = Arc::new(Mutex::new(Seen::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (t_seen, t_stop) = (seen.clone(), stop.clone());
        // The thread owns the socket: the port is released when it ends.
        let handle = std::thread::Builder::new()
            .name("klight-artnet-scan".into())
            .spawn(move || supervise(&socket, poll, idle, &t_seen, &t_stop))?;
        Ok(Self {
            seen,
            stop,
            handle: Some(handle),
        })
    }

    /// The nodes that answered lately, ordered by address. Keeps the scanner
    /// running for another `idle`.
    pub fn nodes(&self) -> Vec<ArtNetNode> {
        let now = Instant::now();
        let mut seen = lock(&self.seen);
        seen.asked = now;
        seen.current(now)
    }

    /// Whether the scan goes on (it ends when idle or dropped).
    pub fn is_running(&self) -> bool {
        !self.stop.load(Ordering::SeqCst)
    }
}

/// Whether binding failed because the port belongs to someone else (Windows
/// reports an exclusively bound port as access denied). Any other error is
/// not a reason to fall back to an ephemeral port.
fn port_taken(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied
    )
}

/// Node discovery on demand: the first request for the nodes starts a
/// [`NodeScanner`], which stops [`SCAN_IDLE`] after the last one. So port 6454
/// is held only while the Devices screen is open, not for the whole life of
/// the engine.
pub struct NodeDiscovery {
    start: Box<dyn Fn() -> std::io::Result<NodeScanner> + Send + Sync>,
    scanner: Mutex<Option<NodeScanner>>,
}

impl Default for NodeDiscovery {
    fn default() -> Self {
        Self::with(|| NodeScanner::start(SCAN_IDLE))
    }
}

impl NodeDiscovery {
    /// Uses `start` to create the scanner each time one is needed.
    pub fn with(start: impl Fn() -> std::io::Result<NodeScanner> + Send + Sync + 'static) -> Self {
        Self {
            start: Box::new(start),
            scanner: Mutex::new(None),
        }
    }

    /// The nodes seen so far; starts the scan if it is not running (the
    /// first answers arrive a moment later).
    pub fn nodes(&self) -> Vec<ArtNetNode> {
        let mut slot = self
            .scanner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !slot.as_ref().is_some_and(NodeScanner::is_running) {
            // Joins the ended thread first, so its port is free again.
            *slot = None;
            match (self.start)() {
                Ok(s) => *slot = Some(s),
                Err(e) => {
                    tracing::warn!("cannot look for Art-Net nodes: {e}");
                    return Vec::new();
                }
            }
        }
        slot.as_ref().map(NodeScanner::nodes).unwrap_or_default()
    }
}

impl Drop for NodeScanner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            if h.join().is_err() {
                tracing::error!("the Art-Net node scanner thread panicked");
            }
        }
    }
}

/// Waits `d`, or until `stop` is set. Returns whether to go on.
fn pause(d: Duration, stop: &AtomicBool) -> bool {
    let end = Instant::now() + d;
    while Instant::now() < end {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    !stop.load(Ordering::Relaxed)
}

/// Last line of defence: a panic in the scan restarts it instead of leaving
/// discovery dead until the program is restarted.
fn supervise(
    socket: &UdpSocket,
    poll: SocketAddr,
    idle: Duration,
    seen: &Mutex<Seen>,
    stop: &AtomicBool,
) {
    while !stop.load(Ordering::Relaxed) {
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            scan_loop(socket, poll, idle, seen, stop);
        }));
        if run.is_err() {
            tracing::error!("Art-Net scanner panicked: restarting");
            if !pause(RETRY_AFTER, stop) {
                return;
            }
        }
    }
}

/// How long the scanner waits after an error before trying again.
const RETRY_AFTER: Duration = Duration::from_secs(1);

fn scan_loop(
    socket: &UdpSocket,
    poll: SocketAddr,
    idle: Duration,
    seen: &Mutex<Seen>,
    stop: &AtomicBool,
) {
    let poll_packet = encode_poll();
    let mut last_poll: Option<Instant> = None;
    let mut failing = false;
    let mut buf = [0u8; 1024];
    while !stop.load(Ordering::Relaxed) {
        if lock(seen).asked.elapsed() >= idle {
            tracing::debug!("nobody asks for Art-Net nodes: scanner stopped");
            stop.store(true, Ordering::SeqCst);
            return;
        }
        if last_poll.is_none_or(|t| t.elapsed() >= POLL_EVERY) {
            if let Err(e) = send_all(socket, &poll_packet, &destinations(poll)) {
                tracing::debug!("cannot poll Art-Net nodes: {e}");
            }
            last_poll = Some(Instant::now());
        }
        match socket.recv_from(&mut buf) {
            Ok((n, SocketAddr::V4(from))) => {
                failing = false;
                let node = buf.get(..n).and_then(|p| parse_poll_reply(p, *from.ip()));
                if let Some(node) = node {
                    lock(seen).record(node, Instant::now());
                }
            }
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            // An ICMP "port unreachable" for an earlier poll shows up as a
            // reset on some systems: not a reason to stop.
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
            Err(e) => {
                if !failing {
                    tracing::warn!("Art-Net scanner: {e}, retrying");
                }
                failing = true;
                if !pause(RETRY_AFTER, stop) {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dmx_packet_layout() {
        let mut u = [0u8; 512];
        u[0] = 0xAA;
        u[511] = 0x55;
        let mut p = [0u8; DMX_PACKET_LEN];
        // Port-address 0x1234: net 0x12, sub-net 3, universe 4.
        encode_dmx(7, 0x1234, &u, &mut p);
        assert_eq!(&p[..8], b"Art-Net\0");
        assert_eq!(&p[8..10], &[0x00, 0x50]);
        assert_eq!(&p[10..12], &[0, 14]);
        assert_eq!(p[12], 7);
        assert_eq!(p[14], 0x34);
        assert_eq!(p[15], 0x12);
        assert_eq!(&p[16..18], &[0x02, 0x00]);
        assert_eq!(p[18], 0xAA);
        assert_eq!(p[529], 0x55);
    }

    #[test]
    fn sequence_skips_zero() {
        assert_eq!(next_sequence(0), 1);
        assert_eq!(next_sequence(254), 255);
        assert_eq!(next_sequence(255), 1);
    }

    #[test]
    fn address_parsing() {
        assert_eq!(ArtNetOutput::parse_address(None), Ok(None));
        assert_eq!(ArtNetOutput::parse_address(Some(" ")), Ok(None));
        assert_eq!(
            ArtNetOutput::parse_address(Some("192.168.1.20")),
            Ok(Some("192.168.1.20:6454".parse().unwrap()))
        );
        assert_eq!(
            ArtNetOutput::parse_address(Some("127.0.0.1:7000")),
            Ok(Some("127.0.0.1:7000".parse().unwrap()))
        );
        assert!(ArtNetOutput::parse_address(Some("node.local")).is_err());
    }

    #[test]
    fn only_a_taken_port_makes_the_scanner_fall_back() {
        use std::io::{Error, ErrorKind};
        assert!(port_taken(&Error::from(ErrorKind::AddrInUse)));
        assert!(port_taken(&Error::from(ErrorKind::PermissionDenied)));
        assert!(!port_taken(&Error::from(ErrorKind::OutOfMemory)));
        assert!(!port_taken(&Error::from(ErrorKind::InvalidInput)));
    }

    /// Builds the reply of a node with one output (universe 5 of net 1,
    /// sub-net 2) and one input.
    pub(crate) fn sample_reply(ip: [u8; 4]) -> Vec<u8> {
        let mut r = vec![0u8; 239];
        r[..8].copy_from_slice(b"Art-Net\0");
        r[8..10].copy_from_slice(&[0x00, 0x21]);
        r[10..14].copy_from_slice(&ip);
        r[18] = 1;
        r[19] = 2;
        r[26..26 + 4].copy_from_slice(b"Node");
        r[44..44 + 9].copy_from_slice(b"Long name");
        r[173] = 2;
        r[174] = 0x80;
        r[175] = 0x40;
        r[186 + 1] = 0x03;
        r[190] = 0x05;
        r
    }

    #[test]
    fn poll_reply_is_parsed() {
        let node = parse_poll_reply(&sample_reply([10, 0, 0, 7]), Ipv4Addr::LOCALHOST);
        let node = node.expect("a valid reply");
        assert_eq!(node.ip, Ipv4Addr::new(10, 0, 0, 7));
        assert_eq!(node.short_name, "Node");
        assert_eq!(node.long_name, "Long name");
        assert_eq!(node.output_universes, vec![0x0125]);
        assert_eq!(node.input_universes, vec![0x0123]);
    }

    #[test]
    fn reply_without_an_address_uses_the_sender() {
        let from = Ipv4Addr::new(192, 168, 0, 9);
        let node = parse_poll_reply(&sample_reply([0; 4]), from).expect("a valid reply");
        assert_eq!(node.ip, from);
    }

    #[test]
    fn garbage_is_not_a_reply() {
        let from = Ipv4Addr::LOCALHOST;
        assert!(parse_poll_reply(&[], from).is_none());
        assert!(parse_poll_reply(&[0; 300], from).is_none());
        let mut other = sample_reply([1, 2, 3, 4]);
        other[9] = 0x50; // ArtDmx, not a reply
        assert!(parse_poll_reply(&other, from).is_none());
        let short = sample_reply([1, 2, 3, 4]);
        assert!(parse_poll_reply(&short[..100], from).is_none());
    }

    #[test]
    fn poll_packet_layout() {
        let p = encode_poll();
        assert_eq!(&p[..8], b"Art-Net\0");
        assert_eq!(&p[8..10], &[0x00, 0x20]);
    }

    #[test]
    fn replies_of_one_node_are_merged() {
        let mut seen = Seen::new();
        let now = Instant::now();
        for (bind, universe) in [(1u8, 0x05u8), (2, 0x09), (3, 0x0A)] {
            let mut r = sample_reply([10, 0, 0, 7]);
            r[190] = universe;
            r[211] = bind; // BindIndex
            r[212] = 0x0E; // Status2, the same in every reply
            seen.record(parse_poll_reply(&r, Ipv4Addr::LOCALHOST).unwrap(), now);
        }
        seen.record(
            parse_poll_reply(&sample_reply([10, 0, 0, 8]), Ipv4Addr::LOCALHOST).unwrap(),
            now,
        );
        let nodes = seen.current(now);
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].ip, Ipv4Addr::new(10, 0, 0, 7));
        assert_eq!(nodes[0].output_universes, vec![0x0125, 0x0129, 0x012A]);
        assert_eq!(nodes[1].ip, Ipv4Addr::new(10, 0, 0, 8));
    }

    #[test]
    fn silent_nodes_expire() {
        let mut seen = Seen::new();
        let now = Instant::now();
        seen.record(
            parse_poll_reply(&sample_reply([10, 0, 0, 7]), Ipv4Addr::LOCALHOST).unwrap(),
            now,
        );
        assert!(seen.current(now + NODE_TTL).is_empty());
    }

    #[test]
    fn a_poisoned_node_list_is_still_usable() {
        let seen = Arc::new(Mutex::new(Seen::new()));
        let s = seen.clone();
        let _ = std::thread::spawn(move || {
            let _guard = s.lock().unwrap();
            panic!("poison");
        })
        .join();
        assert!(seen.is_poisoned());
        let node = parse_poll_reply(&sample_reply([10, 0, 0, 7]), Ipv4Addr::LOCALHOST).unwrap();
        lock(&seen).record(node, Instant::now());
        assert_eq!(lock(&seen).current(Instant::now()).len(), 1);
    }

    #[test]
    fn only_a_broadcast_is_spread_over_the_interfaces() {
        let unicast: SocketAddr = "192.168.1.20:6454".parse().unwrap();
        assert_eq!(destinations(unicast), vec![unicast]);
        let all: SocketAddr = "255.255.255.255:6454".parse().unwrap();
        let spread = destinations(all);
        assert!(!spread.is_empty());
        assert!(spread.iter().all(|d| d.port() == 6454));
    }

    #[test]
    fn broadcasts_skip_virtual_interfaces() {
        assert!(broadcasts_on("eth0", false, false));
        assert!(broadcasts_on("enp3s0", false, false));
        assert!(broadcasts_on("wlan0", false, false));
        assert!(broadcasts_on("br0", false, false), "a bridge of the LAN");
        assert!(!broadcasts_on("lo", true, false));
        assert!(!broadcasts_on("ppp0", false, true));
        for name in [
            "docker0",
            "br-1a2b3c",
            "veth12ab",
            "virbr0",
            "tun0",
            "wg0",
            "tailscale0",
        ] {
            assert!(!broadcasts_on(name, false, false), "{name}");
        }
    }
}
