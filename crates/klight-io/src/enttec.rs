//! Enttec DMX USB Pro and Open DMX drivers.

use crate::driver::DriverError;

/// Label of the "Output Only Send DMX Packet" request.
pub const LABEL_SEND_DMX: u8 = 6;
const START: u8 = 0x7E;
const END: u8 = 0xE7;
/// Size of a Pro "send DMX" packet for a full universe.
pub const PRO_PACKET_LEN: usize = 4 + 513 + 1;

/// Label of the Mk2 "send DMX on output 2" request (API2).
pub const LABEL_SEND_DMX_PORT2: u8 = 0xA9;
/// Label of the "set API key" request; with the Mk2 key it enables API2.
pub const LABEL_SET_API_KEY: u8 = 13;
/// Label of the Mk2 "port assignment" request.
pub const LABEL_PORT_ASSIGNMENT: u8 = 0xCB;
/// The Mk2 API2 key as sent on the wire (least significant byte first).
/// Taken from a community implementation (ofxDmx), not from Enttec's
/// documentation, which is only given on request.
pub const MK2_API_KEY: [u8; 4] = [0xAD, 0x88, 0xD0, 0xC8];
/// Port assignment payload: both outputs enabled for DMX.
pub const MK2_PORTS_ENABLED: [u8; 2] = [1, 1];

/// Encodes a message with a small payload: `0x7E, label, len LSB, len MSB,
/// data, 0xE7`. Used for the Mk2 setup, never in the steady state. Data that
/// does not fit the 16-bit length is refused, not truncated.
pub fn encode_message(label: u8, data: &[u8]) -> Result<Vec<u8>, DriverError> {
    let len = u16::try_from(data.len())
        .map_err(|_| DriverError::Config(format!("message of {} bytes is too long", data.len())))?;
    let [lsb, msb] = len.to_le_bytes();
    let mut out = Vec::with_capacity(data.len() + 5);
    out.extend_from_slice(&[START, label, lsb, msb]);
    out.extend_from_slice(data);
    out.push(END);
    Ok(out)
}

/// Encodes a full universe as an Enttec Pro packet:
/// `0x7E, label, len LSB, len MSB, start code 0x00, 512 channels, 0xE7`.
pub fn encode_pro_packet(universe: &[u8; 512], out: &mut [u8; PRO_PACKET_LEN]) {
    encode_dmx_packet(LABEL_SEND_DMX, universe, out);
}

/// Same packet with the label of the output it goes to.
pub fn encode_dmx_packet(label: u8, universe: &[u8; 512], out: &mut [u8; PRO_PACKET_LEN]) {
    let len: u16 = 513;
    let [lsb, msb] = len.to_le_bytes();
    let (header, rest) = out.split_at_mut(5);
    header.copy_from_slice(&[START, label, lsb, msb, 0x00]);
    let (data, tail) = rest.split_at_mut(512);
    data.copy_from_slice(universe);
    if let Some(end) = tail.first_mut() {
        *end = END;
    }
}

pub use klight_model::patch::{open_dmx_period_us, OPEN_DMX_MAX_HZ};

#[cfg(feature = "serial")]
pub use serial::{EnttecPro, EnttecProMk2, Mk2Hub, OpenDmx};

#[cfg(feature = "serial")]
mod serial {
    use std::collections::BTreeMap;
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, Weak};
    use std::time::{Duration, Instant};

    use serialport::{DataBits, Parity, SerialPort, StopBits};

    use super::{
        encode_dmx_packet, encode_message, encode_pro_packet, LABEL_PORT_ASSIGNMENT,
        LABEL_SEND_DMX, LABEL_SEND_DMX_PORT2, LABEL_SET_API_KEY, MK2_API_KEY, MK2_PORTS_ENABLED,
        PRO_PACKET_LEN,
    };
    use crate::driver::{DriverError, DriverState, DriverStatus, FrameTiming, OutputDriver};

    fn io_err(e: impl std::fmt::Display) -> DriverError {
        DriverError::Io(e.to_string())
    }

    /// Enttec DMX USB Pro: the widget repeats the last frame by itself, so
    /// the stage keeps its look even if the engine stops.
    pub struct EnttecPro {
        port_name: String,
        serial_number: Option<String>,
        port: Option<Box<dyn SerialPort>>,
        packet: [u8; PRO_PACKET_LEN],
    }

    impl EnttecPro {
        pub fn new(port_name: &str, serial_number: Option<String>) -> Self {
            Self {
                port_name: port_name.to_owned(),
                serial_number,
                port: None,
                packet: [0; PRO_PACKET_LEN],
            }
        }
    }

    impl OutputDriver for EnttecPro {
        fn open(&mut self) -> Result<(), DriverError> {
            let port = serialport::new(&self.port_name, 115_200)
                .timeout(Duration::from_millis(200))
                .open()
                .map_err(io_err)?;
            self.port = Some(port);
            Ok(())
        }

        fn send_frame(&mut self, universe: &[u8; 512]) -> Result<(), DriverError> {
            let port = self.port.as_mut().ok_or(DriverError::NotOpen)?;
            encode_pro_packet(universe, &mut self.packet);
            port.write_all(&self.packet).map_err(io_err)?;
            port.flush().map_err(io_err)
        }

        fn close(&mut self) {
            self.port = None;
        }

        fn status(&self) -> DriverStatus {
            DriverStatus {
                state: if self.port.is_some() {
                    DriverState::Ok
                } else {
                    DriverState::Disconnected
                },
                port: Some(self.port_name.clone()),
                serial_number: self.serial_number.clone(),
                hardware_buffer: true,
                timing: None,
            }
        }
    }

    /// The serial connection of one Mk2, shared by the drivers of its two
    /// outputs (a serial port can be opened only once).
    pub struct Mk2Link {
        port: Mutex<Box<dyn SerialPort>>,
        /// A write failed: the hub opens a new connection for the next driver.
        broken: AtomicBool,
    }

    /// Hands out the [`Mk2Link`] of a device, opening it (and enabling the
    /// second output) the first time. Shared by every Mk2 driver of a factory.
    #[derive(Debug, Default)]
    pub struct Mk2Hub {
        links: Mutex<BTreeMap<String, Weak<Mk2Link>>>,
    }

    impl Mk2Hub {
        fn link(&self, key: &str, port_name: &str) -> Result<Arc<Mk2Link>, DriverError> {
            let mut links = self
                .links
                .lock()
                .map_err(|_| DriverError::Io("Mk2 hub lock poisoned".into()))?;
            // Forget the links no driver holds any more.
            links.retain(|_, l| l.strong_count() > 0);
            if let Some(link) = links.get(key).and_then(Weak::upgrade) {
                if !link.broken.load(Ordering::Relaxed) {
                    return Ok(link);
                }
            }
            let mut port = serialport::new(port_name, 115_200)
                .timeout(Duration::from_millis(200))
                .open()
                .map_err(io_err)?;
            // Enable API2, then the two outputs. The device needs a moment
            // after each request (200 ms, as other implementations wait).
            for msg in [
                encode_message(LABEL_SET_API_KEY, &MK2_API_KEY)?,
                encode_message(LABEL_PORT_ASSIGNMENT, &MK2_PORTS_ENABLED)?,
            ] {
                port.write_all(&msg).map_err(io_err)?;
                port.flush().map_err(io_err)?;
                std::thread::sleep(Duration::from_millis(200));
            }
            let link = Arc::new(Mk2Link {
                port: Mutex::new(port),
                broken: AtomicBool::new(false),
            });
            links.insert(key.to_owned(), Arc::downgrade(&link));
            Ok(link)
        }
    }

    /// One of the two DMX outputs of an Enttec DMX USB Pro Mk2.
    pub struct EnttecProMk2 {
        hub: Arc<Mk2Hub>,
        port_name: String,
        serial_number: Option<String>,
        /// 1 or 2.
        output: u8,
        link: Option<Arc<Mk2Link>>,
        packet: [u8; PRO_PACKET_LEN],
    }

    impl EnttecProMk2 {
        pub fn new(
            hub: Arc<Mk2Hub>,
            port_name: &str,
            serial_number: Option<String>,
            output: u8,
        ) -> Self {
            Self {
                hub,
                port_name: port_name.to_owned(),
                serial_number,
                output,
                link: None,
                packet: [0; PRO_PACKET_LEN],
            }
        }
    }

    impl OutputDriver for EnttecProMk2 {
        fn open(&mut self) -> Result<(), DriverError> {
            let key = self.serial_number.as_deref().unwrap_or(&self.port_name);
            self.link = Some(self.hub.link(key, &self.port_name)?);
            Ok(())
        }

        fn send_frame(&mut self, universe: &[u8; 512]) -> Result<(), DriverError> {
            let link = self.link.as_ref().ok_or(DriverError::NotOpen)?;
            if link.broken.load(Ordering::Relaxed) {
                // Let go of the connection: a serial port opens only once,
                // so the hub can reopen it only when every driver of the
                // device has dropped the old handle.
                self.link = None;
                return Err(DriverError::Io("Mk2 connection lost".into()));
            }
            let label = if self.output == 2 {
                LABEL_SEND_DMX_PORT2
            } else {
                LABEL_SEND_DMX
            };
            encode_dmx_packet(label, universe, &mut self.packet);
            let mut port = link
                .port
                .lock()
                .map_err(|_| DriverError::Io("Mk2 port lock poisoned".into()))?;
            let written = port
                .write_all(&self.packet)
                .and_then(|()| port.flush())
                .map_err(io_err);
            if written.is_err() {
                link.broken.store(true, Ordering::Relaxed);
                drop(port);
                self.link = None;
            }
            written
        }

        fn close(&mut self) {
            self.link = None;
        }

        fn status(&self) -> DriverStatus {
            DriverStatus {
                state: match &self.link {
                    Some(l) if l.broken.load(Ordering::Relaxed) => DriverState::Degraded,
                    Some(_) => DriverState::Ok,
                    None => DriverState::Disconnected,
                },
                port: Some(self.port_name.clone()),
                serial_number: self.serial_number.clone(),
                hardware_buffer: true,
                timing: None,
            }
        }
    }

    /// Enttec Open DMX (bare FTDI): the PC generates break, MAB and the
    /// frame. If the engine stops, the output stops ("no hardware buffer").
    pub struct OpenDmx {
        port_name: String,
        serial_number: Option<String>,
        port: Option<Box<dyn SerialPort>>,
        frame: [u8; 513],
        timing: FrameTiming,
        period_us: u64,
    }

    impl OpenDmx {
        pub fn new(port_name: &str, serial_number: Option<String>, period_us: u64) -> Self {
            Self {
                port_name: port_name.to_owned(),
                serial_number,
                port: None,
                frame: [0; 513],
                timing: FrameTiming::default(),
                period_us,
            }
        }
    }

    fn spin_for(d: Duration) {
        let start = Instant::now();
        while start.elapsed() < d {
            std::hint::spin_loop();
        }
    }

    impl OutputDriver for OpenDmx {
        fn open(&mut self) -> Result<(), DriverError> {
            let port = serialport::new(&self.port_name, 250_000)
                .data_bits(DataBits::Eight)
                .stop_bits(StopBits::Two)
                .parity(Parity::None)
                .timeout(Duration::from_millis(100))
                .open()
                .map_err(io_err)?;
            self.port = Some(port);
            Ok(())
        }

        fn send_frame(&mut self, universe: &[u8; 512]) -> Result<(), DriverError> {
            let port = self.port.as_mut().ok_or(DriverError::NotOpen)?;
            let t0 = Instant::now();
            // Break >= 88 us (we aim for ~110 us; sleep granularity is coarse).
            port.set_break().map_err(io_err)?;
            spin_for(Duration::from_micros(110));
            port.clear_break().map_err(io_err)?;
            let t1 = Instant::now();
            // Mark after break >= 8 us.
            spin_for(Duration::from_micros(12));
            let t2 = Instant::now();
            let (start, data) = self.frame.split_at_mut(1);
            if let Some(s) = start.first_mut() {
                *s = 0x00;
            }
            data.copy_from_slice(universe);
            port.write_all(&self.frame).map_err(io_err)?;
            port.flush().map_err(io_err)?;
            let t3 = Instant::now();
            let us = |d: Duration| u32::try_from(d.as_micros()).unwrap_or(u32::MAX);
            self.timing = FrameTiming {
                break_us: us(t1 - t0),
                mab_us: us(t2 - t1),
                frame_us: us(t3 - t0),
            };
            Ok(())
        }

        fn close(&mut self) {
            self.port = None;
        }

        fn status(&self) -> DriverStatus {
            DriverStatus {
                state: if self.port.is_some() {
                    DriverState::Ok
                } else {
                    DriverState::Disconnected
                },
                port: Some(self.port_name.clone()),
                serial_number: self.serial_number.clone(),
                hardware_buffer: false,
                timing: Some(self.timing),
            }
        }

        fn min_frame_period_us(&self) -> u64 {
            self.period_us
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pro_packet_layout() {
        let mut u = [0u8; 512];
        u[0] = 0xAA;
        u[511] = 0x55;
        let mut p = [0u8; PRO_PACKET_LEN];
        encode_pro_packet(&u, &mut p);
        assert_eq!(&p[..5], &[0x7E, 6, 0x01, 0x02, 0x00]);
        assert_eq!(p[5], 0xAA);
        assert_eq!(p[516], 0x55);
        assert_eq!(p[517], 0xE7);
        assert_eq!(p.len(), 518);
    }

    #[test]
    fn mk2_second_output_uses_its_own_label() {
        let mut u = [0u8; 512];
        u[3] = 7;
        let mut p = [0u8; PRO_PACKET_LEN];
        encode_dmx_packet(LABEL_SEND_DMX_PORT2, &u, &mut p);
        assert_eq!(&p[..5], &[0x7E, 0xA9, 0x01, 0x02, 0x00]);
        assert_eq!(p[8], 7);
        assert_eq!(p[517], 0xE7);
    }

    #[test]
    fn mk2_setup_messages() {
        assert_eq!(
            encode_message(LABEL_SET_API_KEY, &MK2_API_KEY).unwrap(),
            [0x7E, 13, 4, 0, 0xAD, 0x88, 0xD0, 0xC8, 0xE7]
        );
        assert_eq!(
            encode_message(LABEL_PORT_ASSIGNMENT, &MK2_PORTS_ENABLED).unwrap(),
            [0x7E, 0xCB, 2, 0, 1, 1, 0xE7]
        );
    }

    #[test]
    fn oversized_message_is_refused() {
        let data = vec![0u8; usize::from(u16::MAX) + 1];
        assert!(matches!(
            encode_message(LABEL_SET_API_KEY, &data),
            Err(DriverError::Config(_))
        ));
    }
}
