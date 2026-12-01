//! Art-Net addressing rules shared by the engine, the output driver and the
//! UI (through `klight-wasm`): one implementation, no copies in clients.

use std::net::{Ipv4Addr, SocketAddrV4};

/// UDP port of Art-Net, for both directions.
pub const PORT: u16 = 6454;
/// Highest 15-bit port-address.
pub const MAX_PORT_ADDRESS: u16 = 0x7FFF;

/// Port-address used when the show names none: the universe id minus one, so
/// that universe 1 is Art-Net universe 0.
pub fn default_port_address(universe: u32) -> u16 {
    u16::try_from(universe.saturating_sub(1))
        .unwrap_or(MAX_PORT_ADDRESS)
        .min(MAX_PORT_ADDRESS)
}

/// Whether `value` is a valid 15-bit port-address.
pub fn is_port_address(value: u16) -> bool {
    value <= MAX_PORT_ADDRESS
}

/// Parses a typed port-address: blank is `Ok(None)` (the universe's
/// default), a whole number in `0..=MAX_PORT_ADDRESS` is taken as it is, and
/// anything else is refused, never silently changed.
pub fn parse_port_address(text: &str) -> Result<Option<u16>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<u16>()
        .ok()
        .filter(|v| is_port_address(*v))
        .map(Some)
        .ok_or_else(|| format!("not an Art-Net universe (0..={MAX_PORT_ADDRESS}): {t}"))
}

/// Parses the address of an assignment: an IPv4 address, with a port after a
/// colon if the node does not listen on the Art-Net one. Empty (or `None`)
/// means broadcast and gives `Ok(None)`. Addresses nothing can be sent to
/// (port 0, `0.0.0.0`, multicast) are refused.
pub fn parse_address(address: Option<&str>) -> Result<Option<SocketAddrV4>, String> {
    let Some(a) = address.map(str::trim).filter(|a| !a.is_empty()) else {
        return Ok(None);
    };
    let parsed = a
        .parse::<SocketAddrV4>()
        .or_else(|_| a.parse::<Ipv4Addr>().map(|ip| SocketAddrV4::new(ip, PORT)))
        .map_err(|_| format!("not an IPv4 address: {a}"))?;
    if parsed.port() == 0 {
        return Err(format!("port 0 cannot be sent to: {a}"));
    }
    if parsed.ip().is_unspecified() || parsed.ip().is_multicast() {
        return Err(format!("not the address of a node: {a}"));
    }
    Ok(Some(parsed))
}

/// Checks the Art-Net fields of an output assignment: the address must parse
/// (see [`parse_address`]) and a port-address must be in range. Refused,
/// never clamped.
pub fn check_assignment(address: Option<&str>, port_address: Option<u16>) -> Result<(), String> {
    parse_address(address)?;
    match port_address {
        Some(n) if !is_port_address(n) => {
            Err(format!("Art-Net universe {n} is above {MAX_PORT_ADDRESS}"))
        }
        _ => Ok(()),
    }
}

/// The port-address to pre-select when the user picks a node: a node that
/// outputs exactly one universe says which one the frames must go to,
/// otherwise the current choice stays.
pub fn universe_for_node(node_outputs: &[u16], current: Option<u16>) -> Option<u16> {
    match node_outputs {
        [only] => Some(*only),
        _ => current,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_port_address_follows_the_universe() {
        assert_eq!(default_port_address(1), 0);
        assert_eq!(default_port_address(3), 2);
        assert_eq!(default_port_address(0), 0);
        assert_eq!(default_port_address(u32::MAX), MAX_PORT_ADDRESS);
    }

    #[test]
    fn port_address_range() {
        assert!(is_port_address(0));
        assert!(is_port_address(MAX_PORT_ADDRESS));
        assert!(!is_port_address(MAX_PORT_ADDRESS + 1));
    }

    #[test]
    fn typed_port_addresses_are_taken_or_refused() {
        assert_eq!(parse_port_address(""), Ok(None));
        assert_eq!(parse_port_address(" 7 "), Ok(Some(7)));
        assert_eq!(parse_port_address("32767"), Ok(Some(MAX_PORT_ADDRESS)));
        for bad in ["32768", "40000", "-5", "1.5", "abc"] {
            assert!(parse_port_address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn address_parsing() {
        assert_eq!(parse_address(None), Ok(None));
        assert_eq!(parse_address(Some(" ")), Ok(None));
        assert_eq!(
            parse_address(Some("192.168.1.20")),
            Ok(Some(SocketAddrV4::new(
                Ipv4Addr::new(192, 168, 1, 20),
                PORT
            )))
        );
        assert_eq!(
            parse_address(Some("127.0.0.1:7000")),
            Ok(Some(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 7000)))
        );
        assert!(parse_address(Some("node.local")).is_err());
        assert!(parse_address(Some("1.2.3.4:99999")).is_err());
        assert!(parse_address(Some("1.2.3.4:0")).is_err());
        assert!(parse_address(Some("0.0.0.0")).is_err());
        assert!(parse_address(Some("239.255.0.1:6454")).is_err());
        assert!(parse_address(Some("192.168.1.255")).is_ok());
        assert!(parse_address(Some("255.255.255.255")).is_ok());
    }

    #[test]
    fn assignment_check() {
        assert_eq!(check_assignment(None, None), Ok(()));
        assert_eq!(
            check_assignment(Some("10.0.0.5"), Some(MAX_PORT_ADDRESS)),
            Ok(())
        );
        assert!(check_assignment(Some("node.local"), None).is_err());
        assert!(check_assignment(None, Some(MAX_PORT_ADDRESS + 1)).is_err());
    }

    #[test]
    fn a_single_output_node_sets_the_universe() {
        assert_eq!(universe_for_node(&[5], Some(1)), Some(5));
        assert_eq!(universe_for_node(&[5, 6], Some(1)), Some(1));
        assert_eq!(universe_for_node(&[], None), None);
    }
}
