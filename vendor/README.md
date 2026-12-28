# Vendored code

`librqbit-tracker-comms` is version 9.1.0 from crates.io (Apache-2.0) with one change in `src/tracker_comms_udp.rs`. The original refuses to start on a computer with IPv6 switched off, even when trackers are disabled, which stops all of librqbit. Remove this copy once a release fixes that.
