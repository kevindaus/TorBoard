use socket2::Socket;
use std::{fs, io, net::SocketAddr, path::Path};

const DEVICES: &str = "/sys/class/net";
/// Kinds of network device that VPN programs make: WireGuard and tunnels, and
/// PPP (see `linux/if_arp.h`).
const TUNNELS: [&str; 2] = ["65534", "512"];

pub fn vpns() -> Vec<String> {
    let Ok(devices) = fs::read_dir(DEVICES) else { return Vec::new() };
    let names = devices.filter_map(|d| d.ok()?.file_name().into_string().ok());
    names.filter(|name| is_tunnel(&Path::new(DEVICES).join(name))).collect()
}

fn is_tunnel(device: &Path) -> bool {
    let kind = fs::read_to_string(device.join("type")).unwrap_or_default();
    TUNNELS.contains(&kind.trim()) || device.join("tun_flags").exists()
}

pub fn state(name: &str) -> Option<String> {
    // Anything else is not a device's name, but a path to somewhere else.
    if name.contains('/') || name.trim_matches('.').is_empty() {
        return None;
    }
    fs::read_to_string(Path::new(DEVICES).join(name).join("ifindex")).ok()
}

pub fn keep_to(socket: &Socket, name: &str, address: SocketAddr) -> io::Result<SocketAddr> {
    socket.bind_device(Some(name.as_bytes()))?;
    Ok(address)
}
