#!/usr/bin/env bash
# Checks that nothing leaves or arrives over the normal connection when TorBoard is limited
# to a VPN, including after the VPN drops. Needs Linux, root, iproute2, iptables
# and tcpdump.
#
#   cargo build && sudo tests/vpn.sh
#
#   user --- normal connection ---+
#     \                           internet --- public (a member)
#      \---- VPN --- VPN server --+
set -uo pipefail
cd "$(dirname "$0")/.."
bin="$PWD/target/${PROFILE:-debug}/torboard"
work=$(mktemp -d)
pre="tv$$"
fail=0
ns() { local host=$1; shift; ip netns exec "$pre-$host" "$@"; }
tb() { local host=$1; shift; ns "$host" "$bin" --home "$work/$host" "$@"; }
cleanup() {
    for pid in $(jobs -p); do kill "$pid" 2>/dev/null; done
    wait 2>/dev/null
    for host in net public server user; do ip netns del "$pre-$host" 2>/dev/null; done
    if ((fail)); then echo "logs kept in $work"; else rm -rf "$work"; fi
}
trap cleanup EXIT

for host in net public server user; do ip netns add "$pre-$host"; ns "$host" ip link set lo up; done
ns net ip link add br0 type bridge; ns net ip link set br0 up
for plug in public:203.0.113.10 server:203.0.113.30 user:203.0.113.40; do
    host=${plug%:*}
    ip -n "$pre-$host" link add wan type veth peer name "p-$host" netns "$pre-net"
    ns net ip link set "p-$host" master br0 up
    ns "$host" ip addr add "${plug#*:}/24" dev wan; ns "$host" ip link set wan up
done
ns server sysctl -qw net.ipv4.ip_forward=1
ns server iptables -t nat -A POSTROUTING -o wan -j MASQUERADE
vpn_up() {
    ip -n "$pre-user" link add vpn type veth peer name user netns "$pre-server"
    ns server ip addr add 10.8.0.1/24 dev user; ns server ip link set user up
    ns user ip addr add 10.8.0.2/24 dev vpn; ns user ip link set vpn up
    # As VPN programs do: two routes that win over the normal one.
    ns user ip route add 203.0.113.0/25 via 10.8.0.1 dev vpn
}

entry=/ip4/203.0.113.10/udp/4001/quic-v1
tb public account create >/dev/null 2>&1; tb user account create >/dev/null 2>&1
C=$(tb public community create VPN --post-seconds 0 --join-minutes 0 2>/dev/null)
tb public topic "$C" --nick kevin --title Hi "Over the VPN" >/dev/null
tb public segment seal "$C" >/dev/null
tb public run --no-dht --no-local --port 4001 --public "$entry" --torrent-port 6881 >"$work/public.log" 2>&1 &
sleep 1

# trial <drop command> <extra arguments>: prints the number of TorBoard packets
# seen on the normal connection.
trial() {
    local drop=$1; shift
    rm -rf "$work"/user/communities/*
    vpn_up
    ns user tcpdump -i wan -nn -w "$work/wan.pcap" ip >/dev/null 2>&1 & local dump=$!
    sleep 1
    tb user community join "$C?peer=$entry" "$@" >"$work/join.log" 2>&1 || echo "could not join over the VPN" >&2
    tb user segment fetch "$C" --peer "$entry" --only bittorrent --torrent-peer 203.0.113.10:6881 "$@" >>"$work/join.log" 2>&1 ||
        echo "BitTorrent did not work over the VPN" >&2
    tb user run --peer "$entry" --sync-every 2 "$@" >"$work/user.log" 2>&1 & local run=$!
    sleep 4
    grep -q " connected" "$work/user.log" || echo "did not connect over the VPN" >&2
    ns user $drop
    tb user topic "$C" --nick a --title "After the drop" "x" >/dev/null 2>&1
    sleep 14
    # Stop watching first. Once TorBoard has closed, the operating system itself
    # refuses late packets, over whatever route is left. TorBoard cannot stop
    # that, so people who depend on this need their VPN's own kill switch.
    kill "$dump"; wait "$dump" 2>/dev/null
    kill "$run"; wait "$run" 2>/dev/null
    ip -n "$pre-user" link del vpn 2>/dev/null
    tcpdump -nn -r "$work/wan.pcap" 2>/dev/null | tee "$work/packets" | wc -l
}

for drop in "ip link del vpn" "ip link set vpn down" "ip route del 203.0.113.0/25"; do
    count=$(trial "$drop" --only-device vpn)
    if [ "$count" = 0 ]; then echo "PASS  nothing leaks after: $drop"; else echo "FAIL  $count packets leaked after: $drop"; cat "$work/packets"; fail=1; fi
done
# Without the setting the same drop must leak, or this test proves nothing.
count=$(trial "ip link del vpn" --no-dht --no-local)
if [ "$count" -gt 0 ]; then echo "PASS  the test does notice a leak ($count packets without the setting)"; else echo "FAIL  the test cannot see leaks"; fail=1; fi
exit $fail
