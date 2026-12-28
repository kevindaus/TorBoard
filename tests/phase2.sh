#!/usr/bin/env bash
# Runs the Phase 2 checks with real programs on a small pretend internet built
# from Linux network namespaces. Needs Linux, root, iproute2 and iptables.
#
#   cargo build && sudo tests/phase2.sh
#   cargo build && sudo STRICT=1 tests/phase2.sh    routers that give every
#       connection a new port, where only relayed connections can work
#
#   public ----+---- internet ----+---- router A ---- home A
#   (a member) |                  +---- router B ---- home B
#              +---- outsider
set -uo pipefail
cd "$(dirname "$0")/.."
bin="$PWD/target/${PROFILE:-debug}/torboard"
work=$(mktemp -d)
pre="tb$$"
fail=0 pids=()

pass() { echo "PASS  $1"; }
miss() { echo "FAIL  $1"; fail=1; }
check() { local name=$1; shift; if "$@" >/dev/null 2>&1; then pass "$name"; else miss "$name"; fi; }
ns() { local host=$1; shift; ip netns exec "$pre-$host" "$@"; }
# tb <member> <arguments>: runs torboard on that member's computer.
tb() { local host=$1; shift; ns "$host" "$bin" --home "$work/$host" "$@"; }
serve() {
    local host=$1; shift
    ip netns exec "$pre-$host" "$bin" --home "$work/$host" run --no-dht --no-local --sync-every 4 "$@" >>"$work/$host.log" 2>&1 &
    pids+=($!); eval "pid_$host=$!"
}
stop() { local name="pid_$1"; kill "${!name}" 2>/dev/null; wait "${!name}" 2>/dev/null; }
# Waits up to $1 seconds for a command to succeed.
within() { local end=$((SECONDS + $1)); shift; until "$@"; do ((SECONDS < end)) || return 1; sleep 0.5; done; }
has() { tb "$1" read "$C" 2>/dev/null | grep -qF "$2"; }
lines() { cat "$work/$1/communities/$ID/recent.jsonl" "$work/$1/communities/$ID/segments/"*.jsonl 2>/dev/null | grep -v '"kind":"genesis"' | sort -u; }
same() { [ "$(lines "$1" | wc -l)" -ge "$3" ] && [ "$(lines "$1")" = "$(lines "$2")" ]; }

cleanup() {
    kill "${pids[@]}" 2>/dev/null
    wait 2>/dev/null
    for host in net public outsider ra rb a b; do ip netns del "$pre-$host" 2>/dev/null; done
    if ((fail)); then echo "logs kept in $work"; else rm -rf "$work"; fi
}
trap cleanup EXIT

# --- the pretend internet -----------------------------------------------------
for host in net public outsider ra rb a b; do ip netns add "$pre-$host"; ns "$host" ip link set lo up; done
ns net ip link add br0 type bridge
ns net ip link set br0 up
plug() { # plug <host> <address>: connects a host to the internet
    ip -n "$pre-$1" link add wan type veth peer name "p-$1" netns "$pre-net"
    ns net ip link set "p-$1" master br0 up
    ns "$1" ip addr add "$2/24" dev wan
    ns "$1" ip link set wan up
}
plug public 203.0.113.10; plug outsider 203.0.113.20; plug ra 203.0.113.1; plug rb 203.0.113.2
home() { # home <router> <host> <network> <extra NAT option>
    ip -n "$pre-$1" link add lan type veth peer name wan netns "$pre-$2"
    ns "$1" ip addr add "$3.1/24" dev lan; ns "$1" ip link set lan up
    ns "$2" ip addr add "$3.2/24" dev wan; ns "$2" ip link set wan up
    ns "$2" ip route add default via "$3.1"
    ns "$1" sysctl -qw net.ipv4.ip_forward=1
    ns "$1" iptables -t nat -A POSTROUTING -o wan -j MASQUERADE ${4:-}
    ns "$1" iptables -A FORWARD -i wan -m conntrack ! --ctstate ESTABLISHED,RELATED -j DROP
    ns "$1" iptables -A INPUT -i wan -m conntrack ! --ctstate ESTABLISHED,RELATED -j DROP
}
home ra a 192.168.1 ${STRICT:+--random-fully}
home rb b 192.168.2 ${STRICT:+--random-fully}

entry=/ip4/203.0.113.10/udp/4001/quic-v1
for host in public outsider a b; do tb "$host" account create >/dev/null 2>&1; done
key() { tb "$1" account show; }

# --- identity, metadata and references -----------------------------------------
new() { tb "$1" community create "$2" --post-seconds 0 --join-minutes 0 2>/dev/null; }
C=$(new public "Linux"); ID=${C#torboard:}
P=$(new public "Programming"); O=$(new public "Open source")
tb public ref add "$C" "$P?peer=$entry" --label Programming >/dev/null
tb public ref add "$P" "$O" --label "Open source" >/dev/null
tb public ref add "$O" "$C" --label Linux >/dev/null
topic=$(tb public topic "$C" --nick kevin --title Welcome "The first post")
serve public --port 4001 --public "$entry" --torrent-port 6881
sleep 1

check "a genesis verifies on another machine" tb a community join "$C?peer=$entry" --no-dht --no-local
check "a signed reference appears on another machine" bash -c "ip netns exec $pre-a '$bin' --home '$work/a' ref list $C | grep -q Programming"
tb outsider discover "$C" --peer "$entry" --no-dht --no-local >"$work/graph" 2>/dev/null
check "A -> B -> C -> A ends with 3 communities and 3 links" grep -q "3 communities, 3 links, 1 loops" "$work/graph"
tb b community join "$C?peer=$entry" --no-dht --no-local >/dev/null 2>&1

# --- homes behind routers -------------------------------------------------------
serve a --peer "$entry"; serve b --peer "$entry"
direct() { grep -q "direct connection made" "$work/a.log" "$work/b.log"; }
relayed() { grep -q "connected .*relayed=true" "$work/a.log" && grep -q "connected .*relayed=true" "$work/b.log"; }
if [ -n "${STRICT:-}" ]; then
    check "two homes behind strict routers connect through a member" within 60 relayed
else
    check "two homes behind routers connect directly" within 60 direct
    stop public
    tb a reply "$C" "${topic:0:12}" --nick ann "Sent with the entry peer gone" >/dev/null 2>&1
    check "a post crosses with no third party online" within 15 has b "Sent with the entry peer gone"
fi

# --- posting apart ----------------------------------------------------------------
[ -z "${STRICT:-}" ] || stop public
stop a; stop b
for n in 1 2 3; do
    for host in public a b; do tb "$host" reply "$C" "${topic:0:12}" --nick "$host" "apart $n from $host" >/dev/null 2>&1; done
done
serve public --port 4001 --public "$entry" --torrent-port 6881
serve a --peer "$entry"; serve b --peer "$entry"
converged() { same public a 10 && same a b 10; }
check "three peers who posted apart end with the same records" within 60 converged

# --- limbo ------------------------------------------------------------------------
tb outsider community join "$C?peer=$entry" --no-dht --no-local >/dev/null 2>&1
tb public filter publish-list "$C" --title "No spam" --reason spam "$(key outsider)" >/dev/null
check "the block list reaches its follower" within 30 bash -c "grep -q 'No spam' $work/a/communities/$ID/recent.jsonl"
tb a filter follow-list "$C" "$(key public)"
serve outsider --peer "$entry"
sleep 2
tb outsider topic "$C" --nick spammer --title "Buy now" "Cheap watches" >/dev/null
check "a peer that follows no list receives a listed account" within 40 has b "Cheap watches"
sleep 10
check "a follower of the list never receives it" bash -c "! grep -q 'Cheap watches' $work/a/communities/$ID/recent.jsonl"
check "the listed account sees nothing unusual" has outsider "Cheap watches"
stop outsider

# --- history files -----------------------------------------------------------------
stop public
segment=$(tb public segment seal "$C")
check "history reads as plain text" grep -q '"text":"The first post"' "$segment"
check "an unchanged history file passes" tb public segment verify "$C" "$segment"
mkdir "$work/bad"; sed 's/The first post/The worst post/' "$segment" >"$work/bad/$(basename "$segment")"
check "a changed history file is refused" bash -c "! ip netns exec $pre-public '$bin' --home '$work/public' segment verify $C '$work/bad/$(basename "$segment")'"
serve public --port 4001 --public "$entry" --torrent-port 6881
sleep 2
check "history downloads over BitTorrent" tb b segment fetch "$C" --peer "$entry" --no-dht --no-local --only bittorrent --torrent-peer 203.0.113.10:6881
rm -f "$work"/outsider/communities/"$ID"/segments/*
ns outsider iptables -A OUTPUT -p tcp --dport 6881 -j DROP
tb outsider segment fetch "$C" --peer "$entry" --no-dht --no-local --only direct >"$work/direct" 2>&1
check "history downloads directly with BitTorrent blocked" grep -q "over a direct connection" "$work/direct"

# --- offline ------------------------------------------------------------------------
stop public; stop a; stop b
ns b ip link set wan down
check "threads display with the network off" has b "apart 1 from a"
exit $fail
