#!/bin/sh
# Turns a small Linux server into an always-on computer, which introduces
# TorBoard's members to each other. Run it again to install a newer version.
#
#   sudo sh setup.sh [torboard program] [public IP address]
#
# Without a program it downloads the one of the latest release. Needs systemd.
set -eu

url=https://github.com/kevindaus/TorBoard/releases/latest/download/torboard-linux-x86_64
port=4001
program=${1:-}
ip=${2:-}

fail() { echo "failed: $1" >&2; exit 1; }
[ "$(id -u)" = 0 ] || fail "run this with sudo"
command -v systemctl >/dev/null || fail "this needs a Linux with systemd"
[ "$(uname -m)" = x86_64 ] || [ -n "$program" ] || fail "there is only a program for x86-64 computers"

if [ -z "$ip" ]; then
    # The address this computer itself uses. On a server that is its public one.
    ip=$(ip -4 route get 1.1.1.1 | sed -n 's/.* src \([0-9.]*\).*/\1/p')
fi
case $ip in
    "") fail "found no IP address. Add it at the end: sudo sh setup.sh <program> <address>" ;;
    10.* | 127.* | 192.168.* | 169.254.* | 172.1[6-9].* | 172.2[0-9].* | 172.3[01].* | 100.6[4-9].* | 100.[7-9][0-9].* | 100.1[01][0-9].* | 100.12[0-7].*)
        fail "$ip is a private address. Add the public one at the end: sudo sh setup.sh <program> <address>" ;;
esac

new=$(mktemp)
trap 'rm -f "$new"' EXIT
if [ -n "$program" ]; then
    cp "$program" "$new"
else
    echo "Downloading TorBoard"
    curl -fsSL -o "$new" "$url" || fail "could not download $url"
fi
chmod 755 "$new"
"$new" --version || fail "that program does not run here"
install -m 755 "$new" /usr/local/bin/torboard

cat >/etc/systemd/system/torboard.service <<UNIT
[Unit]
Description=TorBoard, introduces members to each other
Wants=network-online.target
After=network-online.target

[Service]
ExecStart=/usr/local/bin/torboard --home /var/lib/torboard run --no-local --port $port --public /ip4/$ip/udp/$port/quic-v1
Restart=always
RestartSec=10
DynamicUser=yes
StateDirectory=torboard
StateDirectoryMode=0700
LimitNOFILE=8192
MemoryMax=80%
CapabilityBoundingSet=
NoNewPrivileges=yes
PrivateDevices=yes
ProtectHome=yes
ProtectSystem=strict
ProtectKernelModules=yes
ProtectKernelTunables=yes
ProtectControlGroups=yes
RestrictAddressFamilies=AF_INET AF_INET6 AF_NETLINK AF_UNIX

[Install]
WantedBy=multi-user.target
UNIT

if command -v ufw >/dev/null && ufw status | grep -q "Status: active"; then
    ufw allow $port/udp
    ufw allow $port/tcp
fi
systemctl daemon-reload
systemctl enable torboard
since=$(date '+%Y-%m-%d %H:%M:%S')
systemctl restart torboard

address() { journalctl -u torboard --since "$since" -o cat | sed -n "s|^reachable at \(/ip4/$ip/udp/$port/quic-v1/p2p/.*\)|\1|p" | tail -n 1; }
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do
    found=$(address)
    [ -z "$found" ] || break
    sleep 1
done
[ -n "$found" ] || { journalctl -u torboard -n 20 -o cat; fail "it did not start"; }
echo
echo "It runs, and starts by itself with this computer. Its address:"
echo
echo "  $found"
echo
echo "Add that line to crates/torboard-engine/always-on.txt, so that TorBoard knows it."
echo "If the company you rent from has its own firewall, open port $port there for UDP and TCP."
