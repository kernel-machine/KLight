//! Art-Net output (SPEC §9.4): `ArtDmx` frames over UDP, and discovery of the
//! nodes on the network with `ArtPoll` / `ArtPollReply`.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::driver::{DriverError, DriverState, DriverStatus, OutputDriver};

/// UDP port of Art-Net, for both directions.
pub const PORT: u16 = 6454;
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
/// Highest 15-bit port-address.
pub const MAX_PORT_ADDRESS: u16 = 0x7FFF;

/// Port-address used when the show names none: the universe id minus one, so
/// that universe 1 is Art-Net universe 0.
pub fn default_port_address(universe: u32) -> u16 {
    u16::try_from(universe.saturating_sub(1))
        .unwrap_or(MAX_PORT_ADDRESS)
        .min(MAX_PORT_ADDRESS)
}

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
    })
}

fn io_err(e: impl std::fmt::Display) -> DriverError {
    DriverError::Io(e.to_string())
}

/// One Art-Net universe sent to a node, or broadcast.
pub struct ArtNetOutput {
    target: SocketAddr,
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
            port_address: port_address.min(MAX_PORT_ADDRESS),
            socket: None,
            sequence: 0,
            packet: [0; DMX_PACKET_LEN],
        }
    }

    /// Parses the address of an assignment: an IPv4 address, with a port
    /// after a colon if the node does not listen on the Art-Net one. Empty
    /// means broadcast.
    pub fn parse_address(address: Option<&str>) -> Result<Option<SocketAddr>, DriverError> {
        let Some(a) = address.map(str::trim).filter(|a| !a.is_empty()) else {
            return Ok(None);
        };
        a.parse::<SocketAddrV4>()
            .or_else(|_| a.parse::<Ipv4Addr>().map(|ip| SocketAddrV4::new(ip, PORT)))
            .map(|s| Some(SocketAddr::V4(s)))
            .map_err(|_| DriverError::Io(format!("not an IPv4 address: {a}")))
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
        Ok(())
    }

    fn send_frame(&mut self, universe: &[u8; 512]) -> Result<(), DriverError> {
        let socket = self.socket.as_ref().ok_or(DriverError::NotOpen)?;
        self.sequence = next_sequence(self.sequence);
        encode_dmx(self.sequence, self.port_address, universe, &mut self.packet);
        let sent = socket.send_to(&self.packet, self.target).map_err(io_err)?;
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

#[derive(Default)]
struct Seen {
    nodes: BTreeMap<Ipv4Addr, (ArtNetNode, Instant)>,
}

/// Looks for Art-Net nodes in the background, for the whole life of the
/// engine. Dropping it stops the thread.
pub struct NodeScanner {
    seen: Arc<Mutex<Seen>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl NodeScanner {
    /// Listens on the Art-Net port and polls the network (broadcast) every
    /// few seconds. If the port cannot be bound (another program holds it
    /// exclusively) the scanner finds nothing and the error is returned.
    pub fn start() -> std::io::Result<Self> {
        Self::start_on(
            SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT)),
            SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, PORT)),
        )
    }

    /// Like [`Self::start`] with the address to bind and the one to poll
    /// (tests use the loopback and a free port).
    pub fn start_on(bind: SocketAddr, poll: SocketAddr) -> std::io::Result<Self> {
        let socket = socket2::Socket::new(
            socket2::Domain::IPV4,
            socket2::Type::DGRAM,
            Some(socket2::Protocol::UDP),
        )?;
        // Other Art-Net software on this machine listens on the same port.
        socket.set_reuse_address(true)?;
        #[cfg(all(unix, not(any(target_os = "solaris", target_os = "illumos"))))]
        socket.set_reuse_port(true)?;
        socket.set_broadcast(true)?;
        socket.bind(&bind.into())?;
        let socket: UdpSocket = socket.into();
        socket.set_read_timeout(Some(Duration::from_millis(100)))?;
        let seen = Arc::new(Mutex::new(Seen::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (t_seen, t_stop) = (seen.clone(), stop.clone());
        let handle = std::thread::Builder::new()
            .name("klight-artnet-scan".into())
            .spawn(move || scan_loop(&socket, poll, &t_seen, &t_stop))?;
        Ok(Self {
            seen,
            stop,
            handle: Some(handle),
        })
    }

    /// The nodes that answered lately, ordered by address.
    pub fn nodes(&self) -> Vec<ArtNetNode> {
        let Ok(mut seen) = self.seen.lock() else {
            return Vec::new();
        };
        seen.nodes.retain(|_, (_, at)| at.elapsed() < NODE_TTL);
        seen.nodes.values().map(|(n, _)| n.clone()).collect()
    }
}

impl Drop for NodeScanner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn scan_loop(socket: &UdpSocket, poll: SocketAddr, seen: &Mutex<Seen>, stop: &AtomicBool) {
    let poll_packet = encode_poll();
    let mut last_poll: Option<Instant> = None;
    let mut buf = [0u8; 1024];
    while !stop.load(Ordering::Relaxed) {
        if last_poll.is_none_or(|t| t.elapsed() >= POLL_EVERY) {
            if let Err(e) = socket.send_to(&poll_packet, poll) {
                tracing::debug!("cannot poll Art-Net nodes: {e}");
            }
            last_poll = Some(Instant::now());
        }
        match socket.recv_from(&mut buf) {
            Ok((n, SocketAddr::V4(from))) => {
                let node = buf.get(..n).and_then(|p| parse_poll_reply(p, *from.ip()));
                if let (Some(node), Ok(mut seen)) = (node, seen.lock()) {
                    seen.nodes.insert(node.ip, (node, Instant::now()));
                }
            }
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(e) => {
                tracing::warn!("Art-Net scanner stopped: {e}");
                return;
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
    fn default_port_address_follows_the_universe() {
        assert_eq!(default_port_address(1), 0);
        assert_eq!(default_port_address(3), 2);
        assert_eq!(default_port_address(0), 0);
        assert_eq!(default_port_address(u32::MAX), MAX_PORT_ADDRESS);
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
}
