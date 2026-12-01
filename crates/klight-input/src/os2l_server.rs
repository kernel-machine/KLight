//! The OS2L server: one TCP listener per configured OS2L input, advertised on
//! the network as `_os2l._tcp` (DNS-SD) so that the DJ software finds it. All
//! sockets are non-blocking and served by one thread ([`Server::poll`]).

use std::collections::{BTreeMap, BTreeSet};
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

use klight_model::input_map::InputMessage;
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};

use crate::os2l::{Decoder, Message};

const SERVICE_TYPE: &str = "_os2l._tcp.local.";
/// Connections served on one input.
pub const MAX_CLIENTS: usize = 4;
/// A client that lets this much feedback pile up has stopped reading.
const MAX_OUTBOX: usize = 64 * 1024;
/// Pauses of the thread: with a client, whose beats are timed as they are
/// read; with nobody connected yet; with no OS2L input at all.
const WAIT_SERVING: Duration = Duration::from_millis(2);
const WAIT_LISTENING: Duration = Duration::from_millis(20);
const WAIT_UNUSED: Duration = Duration::from_millis(100);
/// Reads taken from one client in one round, so that it cannot starve others.
const READS_PER_ROUND: usize = 16;
/// A silent connection is probed after this long, so that a computer that
/// vanished (cable, Wi-Fi) does not keep a button held.
const KEEPALIVE_AFTER: Duration = Duration::from_secs(5);
const KEEPALIVE_EVERY: Duration = Duration::from_secs(1);
/// No probe is sent while feedback is unacknowledged: after this long without
/// an answer such a connection is given up too. Linux and Android only;
/// elsewhere the system's own retransmission limit applies.
#[cfg(any(target_os = "linux", target_os = "android"))]
const GIVE_UP_AFTER: Duration = Duration::from_secs(15);

/// What happened on the server.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Event {
    /// A client connected: it knows nothing of the lights yet.
    Connected {
        device: String,
    },
    Received {
        device: String,
        message: Message,
    },
    /// A client went away while this control may have been holding something.
    Released {
        device: String,
        control: InputMessage,
    },
    /// The last client of the input went away.
    Empty {
        device: String,
    },
}

struct Client {
    stream: TcpStream,
    peer: SocketAddr,
    decoder: Decoder,
    outbox: Vec<u8>,
    /// Controls last heard on: a button, or a command of half or more.
    held: BTreeSet<InputMessage>,
}

impl Client {
    fn new(stream: TcpStream, peer: SocketAddr) -> std::io::Result<Self> {
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        let keepalive = socket2::TcpKeepalive::new()
            .with_time(KEEPALIVE_AFTER)
            .with_interval(KEEPALIVE_EVERY);
        let options = socket2::SockRef::from(&stream);
        options.set_tcp_keepalive(&keepalive)?;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        options.set_tcp_user_timeout(Some(GIVE_UP_AFTER))?;
        Ok(Self {
            stream,
            peer,
            decoder: Decoder::default(),
            outbox: Vec::new(),
            held: BTreeSet::new(),
        })
    }

    /// Sends what it can of the pending feedback. False if the client is lost.
    fn flush(&mut self) -> bool {
        while !self.outbox.is_empty() {
            match self.stream.write(&self.outbox) {
                Ok(0) => return false,
                Ok(n) => {
                    self.outbox.drain(..n.min(self.outbox.len()));
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return false,
            }
        }
        self.outbox.len() <= MAX_OUTBOX
    }

    /// Reads what has arrived. False if the client is gone.
    fn read(&mut self, device: &str, out: &mut Vec<Event>) -> bool {
        let mut buf = [0u8; 4096];
        for _ in 0..READS_PER_ROUND {
            let n = match self.stream.read(&mut buf) {
                Ok(0) => return false,
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::WouldBlock => return true,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return false,
            };
            for message in self.decoder.push(buf.get(..n).unwrap_or_default()) {
                let event = message.clone().into_event();
                if let Some((control, value)) = event.and_then(|e| e.key_value()) {
                    if value >= 0.5 {
                        self.held.insert(control);
                    } else {
                        self.held.remove(&control);
                    }
                }
                out.push(Event::Received {
                    device: device.to_owned(),
                    message,
                });
            }
        }
        true
    }
}

struct Listener {
    /// As configured (0 lets the system choose).
    port: u16,
    socket: TcpListener,
    clients: Vec<Client>,
    /// The name it is advertised under.
    advertised: Option<String>,
    /// The last accept failed, and was logged: it is not logged again until
    /// one succeeds.
    accept_failed: bool,
}

/// Advertises the inputs with DNS-SD. A failure is logged and the server works
/// anyway: the software can be given the address by hand.
struct Advertiser {
    daemon: Option<ServiceDaemon>,
}

impl Advertiser {
    fn register(&mut self, device: &str, port: u16) -> Option<String> {
        if self.daemon.is_none() {
            self.daemon = ServiceDaemon::new()
                .map_err(|e| tracing::warn!("OS2L cannot be advertised: {e}"))
                .ok();
        }
        let daemon = self.daemon.as_ref()?;
        // A DNS label: no dots, at most 63 bytes.
        let mut instance = format!("kLight {}", device.replace('.', " "));
        while instance.len() > 63 {
            instance.pop();
        }
        // A host name of our own, so as not to answer for the system's one.
        let host = format!("klight-{}-{port}.local.", std::process::id());
        let none: Option<std::collections::HashMap<String, String>> = None;
        let info = ServiceInfo::new(SERVICE_TYPE, &instance, &host, "", port, none).map(|info| {
            let mut info = info.enable_addr_auto();
            // The server listens on IPv4 only.
            info.set_interfaces(vec![IfKind::IPv4]);
            info
        });
        let advertised = info.and_then(|info| {
            let name = info.get_fullname().to_owned();
            daemon.register(info).map(|()| name)
        });
        advertised
            .map_err(|e| tracing::warn!(device, "OS2L cannot be advertised: {e}"))
            .ok()
    }

    fn unregister(&mut self, name: &str) {
        if let Some(daemon) = &self.daemon {
            if let Err(e) = daemon.unregister(name) {
                tracing::warn!("OS2L advertisement not withdrawn: {e}");
            }
        }
    }
}

impl Drop for Advertiser {
    fn drop(&mut self) {
        if let Some(daemon) = self.daemon.take() {
            // Waits a moment for the goodbye to go out.
            match daemon.shutdown() {
                Ok(done) => {
                    if let Err(e) = done.recv_timeout(Duration::from_millis(500)) {
                        tracing::debug!("OS2L advertiser not stopped in time: {e}");
                    }
                }
                Err(e) => tracing::debug!("OS2L advertiser not stopped: {e}"),
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Server {
    listeners: BTreeMap<String, Listener>,
    /// `None` in tests: nothing is announced on the network.
    advertiser: Option<Advertiser>,
    /// The inputs that could not be opened: their port and why.
    failures: BTreeMap<String, (u16, ErrorKind)>,
}

impl Server {
    /// A server that advertises its inputs on the network.
    pub(crate) fn advertised() -> Self {
        Self {
            listeners: BTreeMap::new(),
            advertiser: Some(Advertiser { daemon: None }),
            failures: BTreeMap::new(),
        }
    }

    /// Opens, moves and closes listeners so that there is one for each of the
    /// `wanted` inputs (name → port). Inputs that could not be opened are
    /// tried again at the next call; returned, with why, are those that failed
    /// now and not the same way the call before.
    pub(crate) fn sync(
        &mut self,
        wanted: &BTreeMap<String, u16>,
        out: &mut Vec<Event>,
    ) -> Vec<(String, std::io::Error)> {
        let gone: Vec<String> = self
            .listeners
            .iter()
            .filter(|(name, l)| wanted.get(*name) != Some(&l.port))
            .map(|(name, _)| name.clone())
            .collect();
        for name in gone {
            self.close(&name, out);
        }
        let mut failed = Vec::new();
        self.failures.retain(|name, _| wanted.contains_key(name));
        for (name, &port) in wanted {
            if self.listeners.contains_key(name) {
                continue;
            }
            let socket = TcpListener::bind(("0.0.0.0", port)).and_then(|s| {
                s.set_nonblocking(true)?;
                let bound = s.local_addr()?.port();
                Ok((s, bound))
            });
            match socket {
                Ok((socket, bound)) => {
                    let advertised = self
                        .advertiser
                        .as_mut()
                        .and_then(|a| a.register(name, bound));
                    tracing::info!(device = name, port = bound, "OS2L listening");
                    self.failures.remove(name);
                    self.listeners.insert(
                        name.clone(),
                        Listener {
                            port,
                            socket,
                            clients: Vec::new(),
                            advertised,
                            accept_failed: false,
                        },
                    );
                }
                Err(e) => {
                    let why = (port, e.kind());
                    if self.failures.insert(name.clone(), why) != Some(why) {
                        failed.push((name.clone(), e));
                    }
                }
            }
        }
        failed
    }

    fn close(&mut self, name: &str, out: &mut Vec<Event>) {
        let Some(mut listener) = self.listeners.remove(name) else {
            return;
        };
        if let (Some(a), Some(advertised)) = (&mut self.advertiser, &listener.advertised) {
            a.unregister(advertised);
        }
        let lost: Vec<Client> = listener.clients.drain(..).collect();
        let connected = !lost.is_empty();
        release(name, lost, &[], out);
        if connected {
            out.push(Event::Empty {
                device: name.to_owned(),
            });
        }
    }

    /// The port an input listens on, once open: the one the system chose when
    /// it was configured as 0.
    pub(crate) fn port_of(&self, device: &str) -> Option<u16> {
        let listener = self.listeners.get(device)?;
        Some(listener.socket.local_addr().ok()?.port())
    }

    /// How long to sleep after a round in which nothing happened.
    pub(crate) fn idle_wait(&self) -> Duration {
        if self.listeners.values().any(|l| !l.clients.is_empty()) {
            WAIT_SERVING
        } else if self.listeners.is_empty() {
            WAIT_UNUSED
        } else {
            WAIT_LISTENING
        }
    }

    /// Queues bytes for every client of an input.
    pub(crate) fn send(&mut self, device: &str, bytes: &[u8]) {
        if let Some(l) = self.listeners.get_mut(device) {
            for c in &mut l.clients {
                c.outbox.extend_from_slice(bytes);
            }
        }
    }

    /// Accepts, sends and receives whatever can be without waiting.
    pub(crate) fn poll(&mut self, out: &mut Vec<Event>) {
        for (device, listener) in &mut self.listeners {
            let had_clients = !listener.clients.is_empty();
            let mut lost = Vec::new();
            // Read first: a client that went away makes room for a new one.
            let mut kept = Vec::with_capacity(listener.clients.len());
            for mut client in listener.clients.drain(..) {
                if client.flush() && client.read(device, out) {
                    kept.push(client);
                } else {
                    tracing::info!(device, peer = %client.peer, "OS2L client disconnected");
                    // Usually fails because the other end is gone already.
                    if let Err(e) = client.stream.shutdown(Shutdown::Both) {
                        tracing::debug!(device, peer = %client.peer, "OS2L shutdown: {e}");
                    }
                    lost.push(client);
                }
            }
            listener.clients = kept;
            release(device, lost, &listener.clients, out);
            loop {
                let (stream, peer) = match listener.socket.accept() {
                    Ok(accepted) => accepted,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    // Tried again next round.
                    Err(e) => {
                        if !std::mem::replace(&mut listener.accept_failed, true) {
                            tracing::warn!(device, "OS2L cannot accept a client: {e}");
                        }
                        break;
                    }
                };
                listener.accept_failed = false;
                if listener.clients.len() >= MAX_CLIENTS {
                    tracing::warn!(device, %peer, "OS2L client refused: too many");
                    continue;
                }
                match Client::new(stream, peer) {
                    Ok(client) => {
                        tracing::info!(device, %peer, "OS2L client connected");
                        listener.clients.push(client);
                        out.push(Event::Connected {
                            device: device.clone(),
                        });
                    }
                    Err(e) => tracing::warn!(device, %peer, "OS2L client refused: {e}"),
                }
            }
            if had_clients && listener.clients.is_empty() {
                out.push(Event::Empty {
                    device: device.clone(),
                });
            }
        }
    }
}

/// Releases what the `lost` clients held and no remaining one holds.
fn release(device: &str, lost: Vec<Client>, remaining: &[Client], out: &mut Vec<Event>) {
    let controls: BTreeSet<InputMessage> = lost.into_iter().flat_map(|c| c.held).collect();
    for control in controls {
        if remaining.iter().any(|c| c.held.contains(&control)) {
            continue;
        }
        out.push(Event::Released {
            device: device.to_owned(),
            control,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn wanted() -> BTreeMap<String, u16> {
        BTreeMap::from([("dj".to_owned(), 0)])
    }

    fn open() -> (Server, u16) {
        let mut server = Server::default();
        assert!(server.sync(&wanted(), &mut Vec::new()).is_empty());
        let port = server.port_of("dj").unwrap_or(0);
        (server, port)
    }

    fn connect(port: u16) -> Option<TcpStream> {
        let c = TcpStream::connect(("127.0.0.1", port)).ok()?;
        c.set_read_timeout(Some(Duration::from_millis(20))).ok()?;
        Some(c)
    }

    /// Polls until `count` events arrived (or a few seconds passed).
    fn events(server: &mut Server, count: usize) -> Vec<Event> {
        let mut out = Vec::new();
        let until = Instant::now() + Duration::from_secs(5);
        while out.len() < count && Instant::now() < until {
            server.poll(&mut out);
            std::thread::sleep(Duration::from_millis(1));
        }
        out
    }

    fn button(name: &str, on: bool) -> Event {
        Event::Received {
            device: "dj".into(),
            message: Message::Button {
                name: name.into(),
                page: String::new(),
                on,
            },
        }
    }

    fn released(name: &str) -> Event {
        Event::Released {
            device: "dj".into(),
            control: InputMessage::Os2lButton {
                name: name.into(),
                page: String::new(),
            },
        }
    }

    fn connected() -> Event {
        Event::Connected {
            device: "dj".into(),
        }
    }

    fn empty() -> Event {
        Event::Empty {
            device: "dj".into(),
        }
    }

    fn press(client: &mut TcpStream, name: &str, state: &str) {
        let message = format!(r#"{{"evt":"btn","name":"{name}","state":"{state}"}}"#);
        assert!(client.write_all(message.as_bytes()).is_ok());
    }

    #[test]
    fn receives_from_a_client_and_answers_it() {
        let (mut server, port) = open();
        let Some(mut client) = connect(port) else {
            unreachable!("cannot connect to the server");
        };
        assert_eq!(events(&mut server, 1), vec![connected()]);
        press(&mut client, "a", "on");
        press(&mut client, "a", "off");
        assert_eq!(
            events(&mut server, 2),
            vec![button("a", true), button("a", false)]
        );
        server.send("dj", b"{\"evt\":\"feedback\"}");
        server.poll(&mut Vec::new());
        let mut got = [0u8; 18];
        assert!(client.read_exact(&mut got).is_ok());
        assert_eq!(&got, b"{\"evt\":\"feedback\"}");
        // Nothing was held: leaving releases nothing.
        drop(client);
        assert_eq!(events(&mut server, 1), vec![empty()]);
    }

    #[test]
    fn a_client_that_leaves_releases_what_it_held() {
        let (mut server, port) = open();
        let (Some(mut a), Some(mut b)) = (connect(port), connect(port)) else {
            unreachable!("cannot connect to the server");
        };
        assert_eq!(events(&mut server, 2), vec![connected(), connected()]);
        press(&mut a, "mine", "on");
        press(&mut a, "ours", "on");
        press(&mut a, "gone", "on");
        press(&mut a, "gone", "off");
        assert_eq!(events(&mut server, 4).len(), 4);
        press(&mut b, "ours", "on");
        assert_eq!(events(&mut server, 1), vec![button("ours", true)]);
        drop(a);
        // The other client still holds "ours".
        assert_eq!(events(&mut server, 1), vec![released("mine")]);
        drop(b);
        assert_eq!(events(&mut server, 2), vec![released("ours"), empty()]);
    }

    #[test]
    fn a_client_that_leaves_releases_its_commands_too() {
        let (mut server, port) = open();
        let Some(mut client) = connect(port) else {
            unreachable!("cannot connect to the server");
        };
        assert_eq!(events(&mut server, 1), vec![connected()]);
        let message = br#"{"evt":"cmd","id":1,"param":100}{"evt":"cmd","id":2,"param":100}{"evt":"cmd","id":2,"param":0}"#;
        assert!(client.write_all(message).is_ok());
        assert_eq!(events(&mut server, 3).len(), 3);
        drop(client);
        let released = Event::Released {
            device: "dj".into(),
            control: InputMessage::Os2lCmd { id: 1 },
        };
        assert_eq!(events(&mut server, 2), vec![released, empty()]);
    }

    #[test]
    fn removing_an_input_releases_and_closes() {
        let (mut server, port) = open();
        let Some(mut client) = connect(port) else {
            unreachable!("cannot connect to the server");
        };
        assert_eq!(events(&mut server, 1), vec![connected()]);
        press(&mut client, "a", "on");
        assert_eq!(events(&mut server, 1), vec![button("a", true)]);
        let mut out = Vec::new();
        assert!(server.sync(&BTreeMap::new(), &mut out).is_empty());
        // Whoever shows the input as connected must learn that it is not.
        assert_eq!(out, vec![released("a"), empty()]);
        assert_eq!(server.port_of("dj"), None);
    }

    /// Keepalive probes wait while sent data is unacknowledged: without a
    /// limit of its own, a computer that vanished then keeps a flash lit for
    /// many minutes.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_client_that_acknowledges_nothing_is_given_up_soon() {
        let (mut server, port) = open();
        let Some(_client) = connect(port) else {
            unreachable!("cannot connect to the server");
        };
        assert_eq!(events(&mut server, 1), vec![connected()]);
        let limit = server
            .listeners
            .get("dj")
            .and_then(|l| l.clients.first())
            .and_then(|c| socket2::SockRef::from(&c.stream).tcp_user_timeout().ok())
            .flatten();
        assert!(
            limit.is_some_and(|t| t <= Duration::from_secs(30)),
            "{limit:?}"
        );
    }

    /// The server listens on IPv4: an advertised IPv6 address would refuse
    /// whoever picks it.
    #[test]
    #[ignore = "needs multicast on a network: cargo test -p klight-input -- --ignored"]
    fn only_ipv4_addresses_are_advertised() {
        let mut advertiser = Advertiser { daemon: None };
        let device = format!("test {}", std::process::id());
        let Some(name) = advertiser.register(&device, 8010) else {
            unreachable!("cannot advertise");
        };
        let Ok(browser) = ServiceDaemon::new() else {
            unreachable!("cannot browse");
        };
        let Ok(found) = browser.browse(SERVICE_TYPE) else {
            unreachable!("cannot browse");
        };
        let until = Instant::now() + Duration::from_secs(5);
        let mut addresses = Vec::new();
        while let Ok(event) = found.recv_deadline(until) {
            if let mdns_sd::ServiceEvent::ServiceResolved(info) = event {
                if info.fullname == name {
                    addresses.extend(info.addresses.iter().cloned());
                }
            }
        }
        assert!(!addresses.is_empty(), "the service was not found");
        assert!(addresses.iter().all(|a| a.is_ipv4()), "{addresses:?}");
    }

    /// The thread sleeps for as long as there is nothing to wait for.
    #[test]
    fn waits_longer_with_less_to_serve() {
        let none = Server::default().idle_wait();
        let (mut server, port) = open();
        let listening = server.idle_wait();
        let Some(_client) = connect(port) else {
            unreachable!("cannot connect to the server");
        };
        assert_eq!(events(&mut server, 1), vec![connected()]);
        let serving = server.idle_wait();
        assert!(serving <= Duration::from_millis(2), "{serving:?}");
        assert!(listening >= Duration::from_millis(10), "{listening:?}");
        assert!(none >= Duration::from_millis(50), "{none:?}");
        // Short enough to stop at once.
        assert!(none <= Duration::from_millis(200), "{none:?}");
    }

    #[test]
    fn serves_a_limited_number_of_clients() {
        let (mut server, port) = open();
        let clients: Vec<_> = (0..=MAX_CLIENTS).filter_map(|_| connect(port)).collect();
        assert_eq!(clients.len(), MAX_CLIENTS + 1);
        events(&mut server, MAX_CLIENTS + 1);
        assert_eq!(
            server.listeners.get("dj").map(|l| l.clients.len()),
            Some(MAX_CLIENTS)
        );
    }

    #[test]
    fn a_port_in_use_is_reported_and_tried_again() {
        let taken = TcpListener::bind(("0.0.0.0", 0));
        let Ok(taken) = taken else {
            unreachable!("no free port");
        };
        let port = taken.local_addr().map(|a| a.port()).unwrap_or(0);
        let wanted = BTreeMap::from([("dj".to_owned(), port)]);
        let mut server = Server::default();
        assert_eq!(server.sync(&wanted, &mut Vec::new()).len(), 1);
        // The same failure is not reported at every check.
        assert!(server.sync(&wanted, &mut Vec::new()).is_empty());
        assert_eq!(server.port_of("dj"), None);
        drop(taken);
        assert!(server.sync(&wanted, &mut Vec::new()).is_empty());
        assert_eq!(server.port_of("dj"), Some(port));
    }
}
