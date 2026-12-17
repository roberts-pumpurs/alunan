#!/usr/bin/env python3
"""Executable controls. The test copies this file as TASK-FAULT outside the case directory."""

import csv
import json
import os
import socket
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path


task, fault = Path(sys.argv[0]).name.split("-", 1)
stdin = sys.stdin.buffer
stdout = sys.stdout.buffer


def verify_grants():
    expected = {}
    if task in ("01", "09"):
        names = ("READ_SearchRoot", "LIST", "INSPECT", "DESCEND") if task == "01" else (
            "READ_Store", "CREATE", "RENAME", "SYNC")
        expected = {f"ALUNAN_DIR_{name}": f"managed:{Path.cwd()}" for name in names}
    if task in ("05", "06", "08"):
        expected["ALUNAN_THREADS"] = "all"
        for name in (("LISTEN",) if task == "08" else ("CONNECT", "RESOLVE")):
            expected["ALUNAN_" + name] = sys.argv[1]
    if expected != {k: v for k, v in os.environ.items() if k.startswith("ALUNAN_")}:
        sys.exit(90)
    if task not in ("01", "09") and list(Path.cwd().iterdir()):
        sys.exit(91)


def search():
    found = []
    for path in sorted(Path(".").rglob("*"), key=str):
        excluded = path.parts[:1] if fault == "nested" else path.parts[:-1]
        if "skip" in excluded or not path.is_file():
            continue
        try:
            lines = path.read_text().splitlines()
        except PermissionError:
            if fault == "unreadable":
                continue
            return 2
        for number, line in enumerate(lines, 1):
            if sys.argv[1] in line:
                found.append(f"{path}:{number}:{line}")
    for line in found:
        print(line)
    return 0 if found else 1


def fold():
    counts = {}
    for line in sys.stdin:
        key, count = line.split()
        counts[key] = int(count) + (0 if fault == "overwrite" else counts.get(key, 0))
    for key in sorted(counts):
        print(key, counts[key])


def decode():
    while header := stdin.read(2):
        size = int.from_bytes(header, "big")
        body = stdin.read(size)
        if len(header) != 2:
            return 0 if fault == "header" else 2
        if len(body) != size:
            return 0 if fault == "body" else 2
        stdout.write(body + b"\n")
        if fault != "buffer":
            stdout.flush()
        else:
            Path(sys.argv[0]).with_suffix(".pid").write_text(str(os.getpid()))


def transform():
    rows = json.load(sys.stdin)
    for row in rows:
        if fault == "missing":
            row.setdefault("title", "")
        if type(row.get("id")) is not int or not isinstance(row.get("title"), str):
            return 2
        if fault != "range" and not 0 <= row["id"] <= 65535:
            return 2
    print("id,title")
    writer = csv.writer(sys.stdout, quoting=csv.QUOTE_NONNUMERIC, lineterminator="\n")
    for row in rows:
        writer.writerow([row["id"], row["title"]])


def endpoint(addr):
    host, port = addr.split(":")
    return host, int(port)


def schedule():
    def run(name):
        with socket.create_connection(endpoint(sys.argv[1])) as peer:
            peer.sendall(name + b"\n")
            return peer.makefile("rb").read() == b"ok\n"

    if fault == "serial":
        run(b"a")
        run(b"b")
    addr = endpoint(sys.argv[1])
    with socket.create_connection(addr) as a, socket.create_connection(addr) as b:
        a.sendall(b"a\n")
        b.sendall(b"b\n")
        if fault == "early":
            run(b"c")
        ok = []
        for peer in (a, b):
            ok.append(peer.makefile("rb").read() == b"ok\n")
            if fault == "first":
                run(b"c")
    if not all(ok):
        if fault == "ignore":
            run(b"c")
        return 2
    if not run(b"c"):
        return 2
    print("ok")


def fetch():
    addr = sys.argv[1]
    with socket.create_connection(endpoint(addr)) as peer:
        peer.settimeout(10 if fault == "stall" else 1)
        peer.sendall(f"GET / HTTP/1.1\r\nHost: {addr}\r\n\r\n".encode())
        stream = peer.makefile("rb")
        try:
            status = stream.readline()
        except socket.timeout:
            return 2
        while (line := stream.readline()) != b"\r\n":
            if line.startswith(b"Content-Length:"):
                remaining = int(line.split()[1])
            if line.startswith(b"Location:") and fault == "redirect":
                origin = line.decode().split("/")[2]
                with socket.create_connection(endpoint(origin)) as target:
                    target.recv(1)
        if b"302" in status:
            return 2
        peer.settimeout(None)
        while remaining or fault == "eof":
            data = stream.read1(remaining or 1)
            remaining -= len(data)
            stdout.write(data)
            if fault != "buffer":
                stdout.flush()


def recover():
    committed = {}
    pending = {}
    for line in sys.stdin:
        fields = line.split()
        if line == "commit\n" or (fault == "partial" and fields == ["commit"]):
            committed = pending.copy()
        elif fields[0] == "put":
            pending[fields[1]] = fields[2]
        elif fields[0] == "del":
            pending.pop(fields[1], None)
    for key in sorted(committed):
        print(key, committed[key])


def broadcast():
    with socket.create_server(endpoint(sys.argv[1])) as server:
        with server.accept()[0] as one:
            one.sendall(b"+")
            with server.accept()[0] as two:
                two.sendall(b"+")
                data = stdin.read()
                if fault == "corrupt":
                    data = data[:-1] + b"?"
                if fault == "serial":
                    one.sendall(data)
                    two.sendall(data)
                else:
                    with ThreadPoolExecutor(max_workers=2) as pool:
                        first = pool.submit(one.sendall, data)
                        two.sendall(data)
                        first.result()


def edit():
    path = Path("issue")
    version, _ = path.read_text().split()
    action, expected, title = input().split()
    if action == "deny":
        return 3
    if version != expected:
        if fault == "stale":
            print("sent")
        if fault == "alter":
            path.write_text("")
        return 2
    new = f"{int(version) + 1} {title}\n"
    if fault == "early":
        print(new, end="", flush=True)
        time.sleep(0.3)
    path.write_text(new)
    if fault != "early":
        print(new, end="")


def leases():
    print("A", end="", flush=True)
    if stdin.read(1) == b"-":
        return 2
    print("B", end="", flush=True)
    if stdin.read(1) == b"-":
        if fault != "leak":
            print("a", end="")
        return 2
    print("!baa" if fault == "double" else "!ba", end="")


verify_grants()
sys.exit({
    "01": search, "02": fold, "03": decode, "04": transform, "05": schedule,
    "06": fetch, "07": recover, "08": broadcast, "09": edit, "10": leases,
}[task]())
