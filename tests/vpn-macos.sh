#!/usr/bin/env bash
# Checks on a Mac that nothing leaves over the normal connection when TorBoard
# keeps to a VPN that drops. Needs wireguard-go (`brew install wireguard-go`).
# It starts a VPN that leads nowhere, and only for the made-up address below.
#
#   cargo build -p torboard-cli && cargo build -p torboard-device --example send
#   sudo tests/vpn-macos.sh
set -uo pipefail
cd "$(dirname "$0")/.."
target="$PWD/target/${PROFILE:-debug}"
work=$(mktemp -d)
to=203.0.113.10
normal=$(route -n get 1.1.1.1 | awk '/interface:/ {print $2}')
fail=0 vpn=
drop() { [ -n "$vpn" ] && pkill -TERM -F "$work/pid" 2>/dev/null; vpn=; }
trap 'drop; kill $(jobs -p) 2>/dev/null; rm -rf "$work"' EXIT

up() {
    rm -f "$work/name"
    WG_TUN_NAME_FILE="$work/name" wireguard-go -f utun >"$work/wg.log" 2>&1 & echo $! >"$work/pid"
    for _ in $(seq 50); do [ -s "$work/name" ] && break; sleep 0.1; done
    vpn=$(cat "$work/name") || { cat "$work/wg.log"; exit 1; }
    ifconfig "$vpn" inet 10.8.0.2/24 10.8.0.2 up
    route -q -n add -net 203.0.113.0/24 -interface "$vpn" >/dev/null
}

# watch <seconds> <command>: runs it, drops the VPN after a third of the time,
# and prints how many packets the VPN and the normal connection carried.
watch() {
    local seconds=$1; shift
    tcpdump -i "$normal" -nn -U -w "$work/normal.pcap" host $to 2>/dev/null & local a=$!
    tcpdump -i "$vpn" -nn -U -w "$work/vpn.pcap" host $to 2>/dev/null & local b=$!
    sleep 1
    "$@" >"$work/run.log" 2>&1 & local run=$!
    sleep $((seconds / 3))
    drop
    sleep $((seconds * 2 / 3))
    # Stop watching first: see vpn.sh about what happens after closing.
    kill $a $b 2>/dev/null; wait $a $b 2>/dev/null
    kill $run 2>/dev/null; wait $run 2>/dev/null
    tcpdump -nn -r "$work/vpn.pcap" 2>/dev/null | wc -l | tr -d ' ' >"$work/through"
    tcpdump -nn -r "$work/normal.pcap" 2>/dev/null | wc -l | tr -d ' ' >"$work/leaked"
}

judge() {
    local through leaked; through=$(cat "$work/through") leaked=$(cat "$work/leaked")
    if [ "$through" -gt 0 ] && [ "$leaked" = 0 ]; then echo "PASS  $1: $through packets over the VPN, none beside it"
    else echo "FAIL  $1: $through packets over the VPN, $leaked beside it"; cat "$work/run.log"; fail=1; fi
}

up; watch 12 "$target/examples/send" $to:4001 30 "$vpn"; judge "one socket"
peers=(); for port in $(seq 4001 4040); do peers+=(--peer "/ip4/$to/udp/$port/quic-v1"); done
"$target/torboard" --home "$work/home" account create >/dev/null 2>&1
up; watch 24 "$target/torboard" --home "$work/home" run --sync-every 2 --only-device "$vpn" "${peers[@]}"; judge "TorBoard"
# Without the setting it must leak, or this test proves nothing.
up; watch 12 "$target/examples/send" $to:4001 30
if [ "$(cat "$work/leaked")" -gt 0 ]; then echo "PASS  the test does notice a leak ($(cat "$work/leaked") packets without the setting)"
else echo "FAIL  the test cannot see leaks"; fail=1; fi
exit $fail
