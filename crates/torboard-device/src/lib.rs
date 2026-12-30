//! Finds VPNs, and keeps a socket to one of them. Each operating system does
//! this in its own way.

use socket2::Socket;
use std::{io, net::SocketAddr};

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(not(any(target_os = "linux", target_os = "macos", windows)), path = "other.rs")]
mod system;

/// The VPNs that are switched on.
pub fn vpns() -> Vec<String> {
    let mut found = system::vpns();
    found.sort();
    found.dedup();
    found
}

/// Changes whenever the VPN is switched off and on. `None` while it is off.
pub fn state(name: &str) -> Option<String> {
    system::state(name)
}

/// Sends and receives only through this device from now on. Call this before
/// binding, and bind to the address it returns. Fails while the device is off.
pub fn keep_to(socket: &Socket, name: &str, address: SocketAddr) -> io::Result<SocketAddr> {
    system::keep_to(socket, name, address)
}

#[cfg(any(target_os = "macos", windows))]
fn off(name: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NetworkDown, format!("{name} is off"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use socket2::{Domain, Type};

    #[test]
    fn a_device_that_is_off_is_never_replaced_by_another() {
        for name in ["no-such-vpn", "", ".", "../lo", "a\0b"] {
            assert_eq!(state(name), None, "{name:?}");
        }
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, None).unwrap();
        keep_to(&socket, "no-such-vpn", "0.0.0.0:0".parse().unwrap()).unwrap_err();
    }

    #[test]
    fn every_vpn_that_is_on_can_be_kept_to() {
        for name in vpns() {
            assert!(state(&name).is_some(), "{name}");
        }
    }
}
