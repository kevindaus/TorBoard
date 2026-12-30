use socket2::Socket;
use std::{io, net::SocketAddr};

pub fn vpns() -> Vec<String> {
    Vec::new()
}

pub fn state(_: &str) -> Option<String> {
    None
}

pub fn keep_to(_: &Socket, _: &str, _: SocketAddr) -> io::Result<SocketAddr> {
    Err(io::ErrorKind::Unsupported.into())
}
