use crate::off;
use if_addrs::Interface;
use socket2::Socket;
use std::{
    io,
    net::{IpAddr, SocketAddr},
    num::NonZeroU32,
};

/// What VPNs are called here. The system has some of its own that are always
/// there, but those have no IPv4 address.
const TUNNELS: [&str; 4] = ["utun", "ipsec", "ppp", "tun"];

fn on() -> impl Iterator<Item = Interface> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| matches!(i.ip(), IpAddr::V4(ip) if !ip.is_link_local()))
}

fn index(name: &str) -> Option<(NonZeroU32, IpAddr)> {
    let device = on().find(|i| i.name == name)?;
    Some((NonZeroU32::new(device.index?)?, device.ip()))
}

pub fn vpns() -> Vec<String> {
    on().map(|i| i.name).filter(|name| TUNNELS.iter().any(|kind| name.starts_with(kind))).collect()
}

pub fn state(name: &str) -> Option<String> {
    index(name).map(|(index, ip)| format!("{index} {ip}"))
}

pub fn keep_to(socket: &Socket, name: &str, address: SocketAddr) -> io::Result<SocketAddr> {
    let (index, _) = index(name).ok_or_else(|| off(name))?;
    if address.is_ipv6() {
        socket.bind_device_by_index_v6(Some(index))?;
    } else {
        socket.bind_device_by_index_v4(Some(index))?;
    }
    Ok(address)
}
