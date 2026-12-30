use crate::off;
use socket2::Socket;
use std::{
    ffi::c_void,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    os::windows::io::AsRawSocket,
};
use windows_sys::Win32::{
    Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR},
    NetworkManagement::{
        IpHelper::{
            GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
            IP_ADAPTER_ADDRESSES_LH,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::WinSock::{
        AF_INET, AF_INET6, AF_UNSPEC, IP_UNICAST_IF, IPPROTO_IP, IPPROTO_IPV6, IPV6_UNICAST_IF, SOCKADDR_IN,
        SOCKADDR_IN6, setsockopt,
    },
};

/// Kinds of device that VPN programs make: PPP, Wintun and WireGuard, and
/// tunnels (see `ipifcons.h`).
const TUNNELS: [u32; 3] = [23, 53, 131];
/// OpenVPN's older driver says it is an ordinary network card.
const DRIVERS: [&str; 4] = ["tap-", "wintun", "wireguard", "openvpn"];

struct Device {
    name: String,
    index: u32,
    index_v6: u32,
    is_vpn: bool,
    addresses: Vec<IpAddr>,
}

/// # Safety
/// `text` must be null or end with a zero.
unsafe fn read(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    unsafe {
        let length = (0..).take_while(|n| *text.add(*n) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
    }
}

/// Every device that is switched on.
fn on() -> Vec<Device> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32 * 1024;
    // As u64, so that what is written there is aligned.
    let mut buffer: Vec<u64>;
    // Devices may be added between asking for the size and using it.
    loop {
        buffer = vec![0; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr().cast();
        match unsafe { GetAdaptersAddresses(AF_UNSPEC.into(), flags, std::ptr::null(), first, &mut size) } {
            NO_ERROR => break,
            ERROR_BUFFER_OVERFLOW if size < 16 * 1024 * 1024 => {}
            _ => return Vec::new(),
        }
    }
    let mut found = Vec::new();
    let mut next: *const IP_ADAPTER_ADDRESSES_LH = buffer.as_ptr().cast();
    // The list, and everything it points to, lies in the buffer.
    while let Some(adapter) = unsafe { next.as_ref() } {
        next = adapter.Next;
        if adapter.OperStatus != IfOperStatusUp {
            continue;
        }
        let mut addresses = Vec::new();
        let mut entry = adapter.FirstUnicastAddress;
        while let Some(address) = unsafe { entry.as_ref() } {
            entry = address.Next;
            let socket = address.Address.lpSockaddr;
            match unsafe { socket.as_ref() }.map(|s| s.sa_family) {
                Some(AF_INET) => {
                    let raw = unsafe { (*socket.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr };
                    addresses.push(Ipv4Addr::from(raw.to_ne_bytes()).into());
                }
                Some(AF_INET6) => {
                    let raw = unsafe { (*socket.cast::<SOCKADDR_IN6>()).sin6_addr.u.Byte };
                    addresses.push(Ipv6Addr::from(raw).into());
                }
                _ => {}
            }
        }
        let driver = unsafe { read(adapter.Description) }.to_lowercase();
        found.push(Device {
            name: unsafe { read(adapter.FriendlyName) },
            index: unsafe { adapter.Anonymous1.Anonymous.IfIndex },
            index_v6: adapter.Ipv6IfIndex,
            is_vpn: TUNNELS.contains(&adapter.IfType) || DRIVERS.iter().any(|d| driver.contains(d)),
            addresses,
        });
    }
    found
}

impl Device {
    fn address(&self, v6: bool) -> Option<IpAddr> {
        let usable = |ip: &&IpAddr| match ip {
            IpAddr::V4(ip) => !v6 && !ip.is_link_local(),
            IpAddr::V6(ip) => v6 && !ip.is_unicast_link_local(),
        };
        self.addresses.iter().find(usable).copied()
    }
}

pub fn vpns() -> Vec<String> {
    on().into_iter().filter(|d| d.is_vpn && d.address(false).is_some()).map(|d| d.name).collect()
}

pub fn state(name: &str) -> Option<String> {
    let device = on().into_iter().find(|d| d.name == name)?;
    Some(format!("{} {}", device.index, device.address(false)?))
}

/// Two locks on the same door. The option picks the device for what is sent.
/// The device's own address goes with it, because Windows neither sends from an
/// address over another device, nor accepts what arrives for it on another.
pub fn keep_to(socket: &Socket, name: &str, address: SocketAddr) -> io::Result<SocketAddr> {
    let device = on().into_iter().find(|d| d.name == name).ok_or_else(|| off(name))?;
    let own = device.address(address.is_ipv6()).ok_or_else(|| off(name))?;
    let (level, option, index) = if address.is_ipv6() {
        (IPPROTO_IPV6, IPV6_UNICAST_IF, device.index_v6)
    } else {
        // Only this one is expected in network byte order.
        (IPPROTO_IP, IP_UNICAST_IF, device.index.to_be())
    };
    let value = (&raw const index).cast::<c_void>();
    let done = unsafe { setsockopt(socket.as_raw_socket() as usize, level, option, value.cast(), 4) };
    if done != 0 {
        return Err(io::Error::last_os_error());
    }
    let ip = if address.ip().is_unspecified() { own } else { address.ip() };
    Ok(SocketAddr::new(ip, address.port()))
}
