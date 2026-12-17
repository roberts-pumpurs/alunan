"""Run python3 -B scripts/build-phases/measure.py /absolute/path/to/alunan."""

import json
import os
import shutil
import socket
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import NamedTuple

import tomllib

EXAMPLES = Path(__file__).resolve().parents[2] / "examples"


class Output(NamedTuple):
    status: int
    stdout: bytes
    stderr: bytes
    reply: bytes = b""


def run(binary, *args, data=b"", **grants):
    result = subprocess.run(
        [binary, *args], env=grants, input=data, capture_output=True, timeout=10, check=False
    )
    return Output(result.returncode, result.stdout, result.stderr)


def search(binary):
    root = binary.parent / "tree"
    root.mkdir(exist_ok=True)
    (root / "file").write_bytes(b"match\n")
    grant = f"managed:{root}"
    return run(
        binary,
        "match",
        ALUNAN_DIR_READ_SearchRoot=grant,
        ALUNAN_DIR_LIST=grant,
        ALUNAN_DIR_INSPECT=grant,
        ALUNAN_DIR_DESCEND=grant,
    )


def tasks(binary):
    return run(binary, data=b'[tasks.check]\ntool = "alunan"\n')


def client(binary):
    return run(binary, ALUNAN_CONNECT="127.0.0.1:8080")


def server(binary):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        address = sock.getsockname()
    grants = {"ALUNAN_THREADS": "all", "ALUNAN_LISTEN": f"{address[0]}:{address[1]}"}
    with subprocess.Popen(
        [binary], env=grants, stdout=subprocess.PIPE, stderr=subprocess.PIPE
    ) as process:
        try:
            deadline = time.monotonic() + 10
            while True:
                try:
                    peer = socket.create_connection(address, timeout=10)
                    break
                except ConnectionRefusedError:
                    if process.poll() is not None or time.monotonic() >= deadline:
                        raise
                    time.sleep(0.02)
            with peer, peer.makefile("rb") as stream:
                peer.sendall(b"GET / HTTP/1.1\r\n\r\n")
                reply = stream.read()
        finally:
            process.terminate()
            try:
                stdout, stderr = process.communicate(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                raise
    return Output(process.returncode, stdout, stderr, reply)


class Target(NamedTuple):
    package: str
    binary: str
    source: str
    before: str
    after: str
    observe: Callable[[Path], Output]
    original: Output
    edited: Output


USAGE = b"Usage: client HOST PATH MESSAGE [--binary] or client HOST PATH --binary-stdin\n"
REPLY = b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
TARGETS = (
    Target(
        "search",
        "recursive",
        "bin/recursive/main.alu",
        'b"./"',
        'b"root/"',
        search,
        Output(0, b"./file:1:match\n", b""),
        Output(0, b"root/file:1:match\n", b""),
    ),
    Target(
        "tasks",
        "tasks",
        "main.alu",
        "Stdout.line(name)",
        "Stdout.write(name)",
        tasks,
        Output(0, b"check\n", b""),
        Output(0, b"check", b""),
    ),
    Target(
        "websocket",
        "client",
        "bin/client.alu",
        "Usage: client",
        "Usage: ws-client",
        client,
        Output(2, b"", USAGE),
        Output(2, b"", USAGE.replace(b"Usage: client", b"Usage: ws-client")),
    ),
    Target(
        "websocket",
        "server",
        "handshake.alu",
        "Bad Request",
        "Invalid Upgrade",
        server,
        Output(0, b"", b"", REPLY),
        Output(0, b"", b"", REPLY.replace(b"Bad Request", b"Invalid Upgrade")),
    ),
)


def phases(path):
    totals = {}
    for line in path.read_text().splitlines():
        name, ns = line.split("\t")
        if not name or not ns.isdecimal():
            raise ValueError(f"invalid probe in {path}: {line!r}")
        totals[name] = totals.get(name, 0) + int(ns)
    return totals


def copy_package(name, work):
    lock = EXAMPLES / name / "alunan.lock"
    for entry in tomllib.loads(lock.read_text())["package"]:
        path = (lock.parent / entry["source"]).resolve()
        dest = work / path.relative_to(EXAMPLES)
        shutil.copytree(path / "src", dest / "src")
        shutil.copyfile(path / "alunan.toml", dest / "alunan.toml")
    package = work / name
    shutil.copyfile(lock, package / "alunan.lock")
    return package


def measure(compiler, target, work):
    package = copy_package(target.package, work)
    source = package / "src" / target.source
    original = source.read_text()
    if original.count(target.before) != 1:
        raise ValueError(f"expected one {target.before!r} in {source}")
    edited = original.replace(target.before, target.after)
    broken = edited + "\nfn broken() -> Int { false }\n"

    home = work / "home"
    home.mkdir()
    binary = work / "program"
    command = [compiler, "build", "--locked", "--bin", target.binary, "-o", binary]
    env = {
        "PATH": os.environ["PATH"],
        "HOME": home,
        "TMPDIR": home,
        "XDG_CACHE_HOME": home / ".cache",
        "CLANG_MODULE_CACHE_PATH": home / "clang",
        "ZIG_GLOBAL_CACHE_DIR": home / "zig-global",
        "ZIG_LOCAL_CACHE_DIR": home / "zig-local",
    }
    rows = []

    def build(state, expected):
        path = work / f"{state}.tsv"
        env["ALUNAN_PHASE_FILE"] = path
        start = time.monotonic_ns()
        result = subprocess.run(command, cwd=package, env=env, capture_output=True, check=False)
        wall = time.monotonic_ns() - start
        diagnostics = Output(result.returncode, result.stdout, result.stderr)
        if expected is None:
            if diagnostics.status != 2 or b"expected Int, found Bool" not in diagnostics.stderr:
                raise AssertionError(
                    f"{target.binary} {state}: expected rejection, got {diagnostics}"
                )
        else:
            if diagnostics.status:
                raise AssertionError(f"{target.binary} {state}: {diagnostics}")
            observed = target.observe(binary)
            if observed != expected:
                raise AssertionError(
                    f"{target.binary} {state}: expected {expected}, got {observed}"
                )
        if state in ("clean", "unchanged", "edit"):
            rows.append(
                {
                    "target": target.binary,
                    "state": state,
                    "wall_ns": wall,
                    "phases_ns": phases(path),
                }
            )
        return diagnostics

    def compare(state, expected, reference):
        actual = build(state, expected)
        if actual != reference:
            raise AssertionError(f"{target.binary} {state}: {actual} differs from {reference}")

    clean = build("clean", target.original)
    if not any((home / "Library/Caches/alunan/proofs-v1").glob("*/*")):
        raise AssertionError(f"{target.binary}: empty proof cache after clean build")
    compare("unchanged", target.original, clean)
    source.write_text(edited)
    edit = build("edit", target.edited)

    source.write_text(broken)
    bad = build("bad", None)
    source.write_text(original)
    compare("repaired", target.original, clean)

    for state, text, expected, reference in (
        ("clean-bad", broken, None, bad),
        ("clean-edit", edited, target.edited, edit),
    ):
        shutil.rmtree(home)
        home.mkdir()
        binary.unlink(missing_ok=True)
        source.write_text(text)
        compare(state, expected, reference)
    return rows


def check_phases(row):
    required = {
        "package_discovery", "package_resolution", "module_resolution", "parse",
        "resolution", "specialization", "lowering", "checking", "verification_plan",
        "verification", "emit_c", "native_driver",
        "linked_verify",
    }
    phases = row["phases_ns"]
    cpu = {"native_compile_cpu", "link_cpu"}
    if "native_reuse" in phases:
        if cpu.intersection(phases):
            raise ValueError("native reuse and compiler job reported together")
    else:
        required.update(cpu)
    if missing := required - phases.keys():
        raise ValueError(f"{row['target']} {row['state']}: missing phases {sorted(missing)}")


if __name__ == "__main__":
    if len(sys.argv) != 2 or not Path(sys.argv[1]).is_absolute():
        sys.exit(__doc__)
    for target in TARGETS:
        with TemporaryDirectory() as work:
            for row in measure(sys.argv[1], target, Path(work).resolve()):
                check_phases(row)
                print(json.dumps(row), flush=True)
