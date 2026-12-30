"""Checks records.jsonl without TorBoard. Needs Python 3 and nothing else.

Run it in this folder:  python3 check.py
On Windows:             py check.py
"""

import hashlib
import json
import pathlib
import sys

# Ed25519 signatures, as in RFC 8032.
P = 2**255 - 19
ORDER = 2**252 + 27742317777372353535851937790883648493
D = -121665 * pow(121666, P - 2, P) % P


def add(a, b):
    e = (a[1] - a[0]) * (b[1] - b[0]) % P
    f = (a[1] + a[0]) * (b[1] + b[0]) % P
    g = 2 * a[3] * b[3] * D % P
    h = 2 * a[2] * b[2] % P
    w, x, y, z = f - e, h - g, h + g, f + e
    return w * x % P, y * z % P, x * y % P, w * z % P


def times(n, point):
    total = (0, 1, 1, 0)
    while n:
        if n & 1:
            total = add(total, point)
        point = add(point, point)
        n >>= 1
    return total


def point(data):
    y = int.from_bytes(data, "little")
    sign, y = y >> 255, y & (2**255 - 1)
    if y >= P:
        raise ValueError("not a key")
    square = (y * y - 1) * pow(D * y * y + 1, P - 2, P) % P
    x = pow(square, (P + 3) // 8, P)
    if (x * x - square) % P:
        x = x * pow(2, (P - 1) // 4, P) % P
    if (x * x - square) % P or (x == 0 and sign):
        raise ValueError("not a key")
    if x & 1 != sign:
        x = P - x
    return x, y, 1, x * y % P


def packed(p):
    inverse = pow(p[2], P - 2, P)
    x, y = p[0] * inverse % P, p[1] * inverse % P
    return (y | (x & 1) << 255).to_bytes(32, "little")


BASE = point((4 * pow(5, P - 2, P) % P).to_bytes(32, "little"))


def signed(key, message, signature):
    r, s = signature[:32], int.from_bytes(signature[32:], "little")
    if len(key) != 32 or len(signature) != 64 or s >= ORDER:
        return False
    k = int.from_bytes(hashlib.sha512(r + key + message).digest(), "little") % ORDER
    x, y, z, t = point(key)
    return packed(add(times(s, BASE), times(k, (P - x, y, z, P - t)))) == r


def text(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def check(line):
    record = json.loads(line)
    header, body = record["header"], record["body"]
    if text(record) != line:
        raise ValueError("the line is not written the way TorBoard writes it")
    if hashlib.sha256(text(body).encode()).hexdigest() != header["body_hash"]:
        raise ValueError("the words do not match the hash in the header")
    name = hashlib.sha256(b"torboard/1/record\0" + text(header).encode()).digest()
    if not signed(bytes.fromhex(header["author"]), name, bytes.fromhex(record["signature"])):
        raise ValueError("the signature is wrong")
    return name.hex(), header, body


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    path = pathlib.Path(__file__).with_name("records.jsonl")
    good = bad = 0
    for number, line in enumerate(path.read_bytes().decode().split("\n"), 1):
        if not line:
            continue
        try:
            name, header, body = check(line)
        except Exception as error:
            bad += 1
            print(f"Line {number}: WRONG, {error}\n")
            continue
        good += 1
        print(f"Line {number}: correct\n  record  {name}\n  account {header['author']}")
        print(f"  kind    {header['kind']}, number {header['number']}, claimed time {header['time']}")
        for field, value in body.items():
            print(f"  {field}: {text(value)}")
        print()
    print(f"{good} correct, {bad} wrong")
    return 1 if bad or not good else 0


if __name__ == "__main__":
    sys.exit(main())
