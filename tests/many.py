#!/usr/bin/env python3
"""Runs many real copies of TorBoard at once, each on its own pretend computer.

Needs Linux, root and iproute2:

    cargo build --release && sudo tests/many.py [copies] [delay in ms] [loss in %]

Delay and loss need the netem kernel module.

The copies share one community. The script measures how long a post takes to
reach all of them, turns some off and on, and checks that all end up with the
same posts. Nothing leaves this computer.
"""

import os
import pathlib
import random
import re
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time

COPIES = int(sys.argv[1]) if len(sys.argv) > 1 else 30
DELAY = float(sys.argv[2]) if len(sys.argv) > 2 else 0
LOSS = float(sys.argv[3]) if len(sys.argv) > 3 else 0
ROOT = pathlib.Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/torboard"
PRE = f"tm{os.getpid()}"
ENTRY = "/ip4/10.77.0.1/udp/4001/quic-v1"
work = pathlib.Path(tempfile.mkdtemp())
random.seed(1)
failed = False


def sh(*command):
    subprocess.run(command, check=True, capture_output=True)


def check(name, ok, more=""):
    global failed
    failed |= not ok
    print(f"{'PASS' if ok else 'FAIL'}  {name}{'  ' + more if more else ''}", flush=True)


class Copy:
    def __init__(self, n):
        self.n, self.ns, self.home = n, f"{PRE}-{n}", work / str(n)
        self.running = None
        sh("ip", "netns", "add", self.ns)
        sh("ip", "-n", self.ns, "link", "set", "lo", "up")
        peer = ("peer", "name", f"p{n}", "netns", f"{PRE}-net")
        sh("ip", "-n", self.ns, "link", "add", "wan", "type", "veth", *peer)
        sh("ip", "-n", f"{PRE}-net", "link", "set", f"p{n}", "master", "br0", "up")
        sh("ip", "-n", self.ns, "addr", "add", f"10.77.{(n + 1) // 256}.{(n + 1) % 256}/16", "dev", "wan")
        sh("ip", "-n", self.ns, "link", "set", "wan", "up")
        if DELAY or LOSS:
            slow = ("netem", "delay", f"{DELAY / 2}ms", "loss", f"{LOSS}%")
            sh("ip", "netns", "exec", self.ns, "tc", "qdisc", "add", "dev", "wan", "root", *slow)

    def start(self, *arguments):
        command = ("ip", "netns", "exec", self.ns, BIN, "--home", self.home, *arguments)
        log = open(work / f"{self.n}.log", "a")
        env = os.environ | {"TORBOARD_LOG": os.environ.get("TORBOARD_LOG", "warn,torboard_engine=info")}
        return subprocess.Popen(command, stdout=subprocess.PIPE, stderr=log, text=True, env=env)

    def tb(self, *arguments):
        process = self.start(*arguments)
        out = process.communicate(timeout=120)[0].strip()
        if process.returncode:
            raise RuntimeError(f"copy {self.n}: {arguments} failed, see {work}/{self.n}.log")
        return out

    def on(self):
        role = ("--port", "4001", "--public", ENTRY) if self.n == 0 else ("--peer", ENTRY)
        self.running = self.start("run", "--no-dht", "--no-local", *role)

    def off(self, crash=False):
        self.running.send_signal(signal.SIGKILL if crash else signal.SIGINT)
        self.running.wait(20)
        self.running = None

    def records(self):
        folder = self.home / "communities" / ID
        files = [folder / "recent.jsonl", *(folder / "segments").glob("*.jsonl")]
        return {line for f in files if f.exists() for line in f.read_text().splitlines()}

    def has(self, text):
        file = self.home / "communities" / ID / "recent.jsonl"
        return file.exists() and text in file.read_text()

    def post(self, title):
        self.tb("topic", LINK, "--nick", f"n{self.n}", "--title", title, "Text of a normal length. " * 12)

    def memory(self):
        status = pathlib.Path(f"/proc/{self.running.pid}/status").read_text()
        return int(re.search(r"VmRSS:\s+(\d+)", status)[1]) / 1024

    def processor(self):
        fields = pathlib.Path(f"/proc/{self.running.pid}/stat").read_text().rsplit(") ", 1)[1].split()
        return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")

    def traffic(self):
        text = subprocess.run(("ip", "-n", self.ns, "-s", "link", "show", "wan"), capture_output=True, text=True).stdout
        numbers = re.findall(r"^\s+(\d+)\s", text, re.M)
        return sum(map(int, numbers[:2])) / 1024


def reach(title, copies, limit=20):
    """Seconds until each copy has it. Missing ones are left out."""
    start, times, left = time.monotonic(), [], list(copies)
    while left and time.monotonic() - start < limit:
        found = [c for c in left if c.has(title)]
        times += [time.monotonic() - start] * len(found)
        left = [c for c in left if c not in found]
        time.sleep(0.05)
    return times


def same(copies, limit):
    start = time.monotonic()
    while time.monotonic() - start < limit:
        sets = [c.records() for c in copies]
        if all(s == sets[0] for s in sets):
            return time.monotonic() - start
        time.sleep(0.5)
    everything = set().union(*sets)
    print("      missing:", {c.n: len(everything - s) for c, s in zip(copies, sets) if s != everything})
    return None


def spread(name, author, copies):
    title = f"{name} by {author.n}"
    author.post(title)
    others = [c for c in copies if c is not author]
    times = reach(title, others)
    return len(others) - len(times), times


def report(name, results):
    missing, times = sum(m for m, _ in results), [t for _, ts in results for t in ts]
    more = f"half within {statistics.median(times):.1f} s, all within {max(times):.1f} s" if times else ""
    check(name, not missing, more + (f", {missing} never" if missing else ""))


copies = []
signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
try:
    sh("ip", "netns", "add", f"{PRE}-net")
    sh("ip", "-n", f"{PRE}-net", "link", "add", "br0", "type", "bridge")
    sh("ip", "-n", f"{PRE}-net", "link", "set", "br0", "up")
    copies = [Copy(n) for n in range(COPIES)]
    for copy in copies:
        copy.tb("account", "create")
    LINK = copies[0].tb("community", "create", "Test", "--post-seconds", "0", "--join-minutes", "0")
    ID = LINK.removeprefix("torboard:")
    copies[0].post("The first post")
    copies[0].on()
    time.sleep(2)

    start = time.monotonic()
    joins = [c.start("community", "join", f"{LINK}?peer={ENTRY}", "--no-dht", "--no-local") for c in copies[1:]]
    joined = [j.wait(120) == 0 for j in joins]
    check(f"{COPIES - 1} copies join at once through one", all(joined), f"{time.monotonic() - start:.1f} s, {sum(joined)} joined")
    for copy in copies[1:]:
        copy.on()
    time.sleep(15)

    report("a post reaches everyone", [spread("Alone", c, copies) for c in random.sample(copies, 6)])

    authors = random.sample(copies, min(20, COPIES))
    start = time.monotonic()
    writing = [c.start("topic", LINK, "--nick", "x", "--title", f"Burst {i} by {c.n}", "Text") for c in authors for i in range(3)]
    written = [w.wait(60) == 0 for w in writing]
    took = same(copies, 90)
    check(f"{sum(written)} posts at once reach everyone", all(written) and took is not None, f"{took or 0:.1f} s")

    before = [(c.traffic(), c.processor()) for c in copies]
    time.sleep(20)
    after = [(c.traffic(), c.processor()) for c in copies]
    traffic = [(a[0] - b[0]) / 20 for a, b in zip(after, before)]
    busy = [(a[1] - b[1]) / 20 * 100 for a, b in zip(after, before)]
    memory = [c.memory() for c in copies]
    for name, values, unit in (("memory", memory, "MB"), ("processor", busy, "%"), ("traffic when idle", traffic, "KB/s")):
        print(f"      {name}: median {statistics.median(values):.1f} {unit}, first copy {values[0]:.1f}, most {max(values):.1f}")

    away = random.sample(copies[1:], COPIES // 3)
    here = [c for c in copies if c not in away]
    for copy in away:
        # Every other one as in a power cut: the rest are not told.
        copy.off(crash=away.index(copy) % 2 == 0)
    missed = [spread("Missed", c, here) for c in random.sample(here, 5)]
    report(f"posts while {len(away)} are off reach the others", missed)
    for copy in away[:3]:
        copy.post(f"Written offline by {copy.n}")
    for copy in away:
        copy.on()
    took = same(copies, 60)
    check("those that were off catch up, and pass on what they wrote", took is not None, f"{took or 0:.1f} s")

    time.sleep(10)  # The ones that came back get to know others first.
    copies[0].off()
    time.sleep(3)
    rest = copies[1:]
    report("posts still spread when the copy that introduced everyone is off", [spread("Without", c, rest) for c in random.sample(rest, 5)])
    dead = [c.n for c in rest if c.running.poll() is not None]
    check("no copy stopped by itself", not dead, str(dead or ""))
finally:
    for copy in copies:
        if copy.running:
            copy.running.kill()
    for copy in copies:
        subprocess.run(("ip", "netns", "del", copy.ns), capture_output=True)
    subprocess.run(("ip", "netns", "del", f"{PRE}-net"), capture_output=True)
    if failed or sys.exc_info()[0]:
        print(f"logs kept in {work}")
    else:
        shutil.rmtree(work)
sys.exit(failed)
