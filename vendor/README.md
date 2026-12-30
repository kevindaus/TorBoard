# Vendored code

Copies of published crates, each with one small change. Go back to the published version once it offers the same.

| Crate | Licence | Change |
|---|---|---|
| `librqbit-tracker-comms` 9.1.0 | Apache-2.0 | Falls back to IPv4. The original refuses to start on a computer with IPv6 switched off, even when trackers are disabled, which stops all of librqbit. See `src/tracker_comms_udp.rs`. |
| `libp2p-quic` 0.14.0 | MIT | Adds `Config::bind_device`, which limits every socket to one network interface. Without it, traffic moves to the normal connection when a VPN drops. How each system does it is in `crates/torboard-device`. See `src/config.rs` and `src/transport.rs`. |
| `libp2p-mdns` 0.49.0 | MIT | Stops its tasks when it is dropped. Without this, an app that switches to VPN-only keeps answering other computers on the local network. See `src/behaviour.rs`. |
| `libp2p-gossipsub` 0.50.1 | MIT | Repeats which topics it follows when one of several connections to a peer closes. Without this, a peer that restarts quickly is never told, and its live posts go nowhere until both have been apart for a while. Its tests are left out. See `src/behaviour.rs`. |
