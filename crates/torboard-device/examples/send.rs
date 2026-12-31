//! Sends a small packet to an address over and over, for the tests that watch
//! what leaves when a VPN drops.
//!
//!     send <address:port> <seconds> [VPN to keep to]

use socket2::{Domain, Socket, Type};
use std::{
    env,
    net::SocketAddr,
    time::{Duration, Instant},
};

fn main() {
    let words: Vec<_> = env::args().collect();
    let to: SocketAddr = words[1].parse().expect("an address and port");
    let long = Duration::from_secs(words[2].parse().expect("seconds"));
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, None).unwrap();
    let mut from = "0.0.0.0:0".parse().unwrap();
    if let Some(vpn) = words.get(3) {
        println!("VPNs that are on: {:?}", torboard_device::vpns());
        from = torboard_device::keep_to(&socket, vpn, from).unwrap();
    }
    socket.bind(&from.into()).unwrap();
    let (began, mut sent, mut failed) = (Instant::now(), 0, 0);
    let mut last = None;
    while began.elapsed() < long {
        match socket.send_to(b"torboard", &to.into()) {
            Ok(_) => sent += 1,
            Err(error) => {
                failed += 1;
                last = Some(error);
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("{sent} sent, {failed} failed, last failure: {last:?}");
}
