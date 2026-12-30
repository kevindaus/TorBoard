//! Finds VPNs. Keeping to one is only possible on Linux so far.

use std::{fs, path::Path};

const DEVICES: &str = "/sys/class/net";
/// Kinds of network device that VPN programs make: WireGuard and tunnels, and
/// PPP (see `linux/if_arp.h`).
const TUNNELS: [&str; 2] = ["65534", "512"];

pub const SUPPORTED: bool = cfg!(target_os = "linux");

/// The VPNs that are switched on.
pub fn all() -> Vec<String> {
    let Ok(devices) = fs::read_dir(DEVICES) else { return Vec::new() };
    let mut found: Vec<_> = devices
        .filter_map(|d| d.ok()?.file_name().into_string().ok())
        .filter(|name| is_tunnel(&Path::new(DEVICES).join(name)))
        .collect();
    found.sort();
    found
}

fn is_tunnel(device: &Path) -> bool {
    let kind = fs::read_to_string(device.join("type")).unwrap_or_default();
    TUNNELS.contains(&kind.trim()) || device.join("tun_flags").exists()
}

/// Changes whenever the VPN is switched off and on. `None` while it is off.
pub fn index(name: &str) -> Option<String> {
    // Anything else is not a device's name, but a path to somewhere else.
    if name.contains('/') || name.trim_matches('.').is_empty() {
        return None;
    }
    fs::read_to_string(Path::new(DEVICES).join(name).join("ifindex")).ok()
}
