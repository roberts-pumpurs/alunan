"""Check each Alunan compiler's bracketed IPv6 hosts against Python 3.11+ ipaddress."""

import argparse
import ipaddress
import os
import subprocess
import tempfile
from pathlib import Path

SOURCE = Path(__file__).with_suffix(".alu").resolve()


def addresses():
    yield from (
        b"",
        b":",
        b":::",
        b":1",
        b"1:",
        b"1::2::3",
        b"12345::",
        b"::00000",
        b"fe80::1%25eth0",
        b"192.0.2.1::",
        b"::192.0.2.1:1",
        b"::1\x00",
        b"ffff:" * 7 + b"ffff",
        b"ffff:" * 6 + b"255.255.255.255",
        b"f" * 250 + b"::",
        b":" * 253,
    )
    # Move the compression point through every gap, including an overfull address.
    fields = [b"aBcD", b"0", b"ffff", b"0000", b"1", b"2", b"3", b"4", b"5"]
    for count in range(len(fields) + 1):
        groups = fields[:count]
        for tail in ([], [b"255.255.255.255"]):
            yield b":".join(groups + tail)
            for gap in range(count + 1):
                yield b":".join(groups[:gap]) + b"::" + b":".join(groups[gap:] + tail)

    for octet in (b"", b"0", b"00", b"01", b"99", b"255", b"256", b"1000", b"-1"):
        for index in range(4):
            parts = [b"192", b"0", b"2", b"1"]
            parts[index] = octet
            yield b"::ffff:" + b".".join(parts)

    for seed in (b"::", b"2001:db8::1", b"1:2:3:4:5:6:7:8", b"::ffff:192.0.2.1"):
        yield seed
        for i in range(len(seed)):
            yield seed[:i] + seed[i + 1 :]
            for byte in range(256):
                yield seed[:i] + bytes([byte]) + seed[i + 1 :]
        for i in range(len(seed) + 1):
            for extra in (b":", b"::", b".", b"0", b"\x00"):
                yield seed[:i] + extra + seed[i:]


def valid(address):
    # IPv6Address accepts scope IDs, which the URI host grammar excludes.
    if b"%" in address:
        return False
    try:
        ipaddress.IPv6Address(address.decode("ascii"))
    except ValueError:
        return False
    return True


def verify(compiler, hosts, data):
    with tempfile.TemporaryDirectory() as temp:
        env = dict(
            os.environ,
            HOME=temp,
            TMPDIR=temp,
            CLANG_MODULE_CACHE_PATH=temp,
            ZIG_GLOBAL_CACHE_DIR=temp,
            ZIG_LOCAL_CACHE_DIR=temp,
            XCRUN_NO_CACHE="1",
        )
        exe = Path(temp) / "parity"
        subprocess.run([compiler, "build", SOURCE, "-o", exe], env=env, check=True)
        actual = subprocess.check_output([exe], input=data, env=env, timeout=60)
    if len(actual) != len(hosts):
        raise SystemExit(f"{compiler} returned {len(actual)} bytes for {len(hosts)} hosts")
    for (host, expected), result in zip(hosts.items(), actual):
        if result != expected:
            raise SystemExit(
                f"{compiler} disagreed on {host!r}, expected {int(expected)}, got {result}"
            )
    print(f"{compiler} passed {len(hosts)} hosts, {sum(hosts.values())} accepted")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compilers", nargs="+", type=Path)
    args = parser.parse_args()
    hosts = {b"[" + address + b"]": valid(address) for address in addresses()}
    hosts.update(
        {
            b"[::]:0": True,
            b"[::1]:65535": True,
            b"[::1]:65536": False,
            b"[::1": False,
            b"[::1]x": False,
            b"[::1]:": False,
        }
    )
    data = b"".join(bytes([len(host)]) + host for host in hosts)
    for compiler in args.compilers:
        verify(compiler.resolve(), hosts, data)


if __name__ == "__main__":
    main()
