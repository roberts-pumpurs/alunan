"""Measure locked WebSocket server checks with one or two release compilers.

Run with Python 3.11+ on macOS or Linux. Each of five rounds checks the server
cold, unchanged and after a private edit. The driver prints JSON Lines after
the invalid edit, repair and clean replays agree. Use --trace separately for
one diagnostic sequence per compiler.
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SERVER = ROOT / "examples/websocket"
CHECK = ["check", "--locked", "--bin", "server"]


def copy_package(work):
    lock = SERVER / "alunan.lock"
    for entry in tomllib.loads(lock.read_text())["package"]:
        package = (SERVER / entry["source"]).resolve()
        dest = work / package.relative_to(ROOT)
        shutil.copytree(package / "src", dest / "src")
        shutil.copyfile(package / "alunan.toml", dest / "alunan.toml")
    shutil.copyfile(lock, work / lock.relative_to(ROOT))
    return work / SERVER.relative_to(ROOT)


def check(compiler, package, home, trace=False):
    command = [compiler, *CHECK]
    if trace:
        command.append("--trace")
    env = {"HOME": home, "TMPDIR": home, "PATH": os.environ["PATH"]}
    with tempfile.TemporaryFile(dir=home) as out, tempfile.TemporaryFile(dir=home) as err:
        start = time.monotonic_ns()
        with subprocess.Popen(command, cwd=package, env=env, stdout=out, stderr=err) as proc:
            _, status, usage = os.wait4(proc.pid, 0)
            wall = time.monotonic_ns() - start
            proc.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        err.seek(0)
        output = proc.returncode, out.read(), err.read()
    rss = usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024)
    cpu = round((usage.ru_utime + usage.ru_stime) * 1_000_000_000)
    return output, {"wall_ns": wall, "cpu_ns": cpu, "peak_rss_bytes": rss}


def arithmetic(stderr):
    units = {"s": 10**9, "ms": 10**6, "µs": 1000, "ns": 1}
    functions = []
    for line in stderr.decode().splitlines():
        if match := re.match(r"(reuse|rerun) arithmetic\((.+)\) ", line):
            action, name = match.groups()
            functions.append(
                {"name": name, "action": action, "query_ns": 0, "work": 0, "queries": []}
            )
        elif line.startswith("proof "):
            name, detail = line[6:].split(" bytes ")
            span, detail = detail.split(" ", 1)
            mode, result, duration, _, work = detail.rsplit(" ", 4)
            value, unit = re.fullmatch(r"([\d.]+)(\D+)", duration).groups()
            ns = round(float(value) * units[unit])
            function = functions[-1]
            if function["name"] != name or function["action"] != "rerun":
                raise ValueError(f"unmatched query: {line}")
            function["queries"].append(
                {"span": span, "mode": mode, "result": result, "ns": ns, "work": int(work)}
            )
            function["query_ns"] += ns
            # Z3 reports cumulative work within each fresh function context.
            function["work"] = int(work)
    if not functions:
        raise ValueError("no arithmetic trace")
    reused = sum(f["action"] == "reuse" for f in functions)
    return {"reuse": reused, "rerun": len(functions) - reused, "functions": functions}


def measure(work, compilers, rounds, trace):
    package = copy_package(work)
    source = package / "src/handshake.alu"
    original = source.read_bytes()
    guard = b"n < 2 || into[n - 2]"
    if original.count(guard) != 1:
        raise ValueError(f"expected one {guard!r} in {source}")
    edited = original.replace(guard, b"n <= 1 || into[n - 2]")
    invalid = original.replace(guard, b"n < 1 || into[n - 2]")
    references = {}
    rows = []

    def compare(version, result):
        status, _, stderr = result
        if version == "invalid":
            if status != 2 or b"cannot prove the subtraction stays nonnegative" not in stderr:
                raise AssertionError(f"expected an unsafe subtraction, got {result!r}")
        elif status != 0:
            raise AssertionError(f"{version} failed: {result!r}")
        expected = references.setdefault(version, result)
        if result != expected:
            raise AssertionError(f"{version}: expected {expected!r}, got {result!r}")

    for number in range(1, rounds + 1):
        order = compilers if number % 2 else reversed(compilers)
        for side, compiler in order:
            home = work / f"{side}-{number}"
            home.mkdir()
            source.write_bytes(original)
            for state in ("cold", "unchanged", "edit"):
                if state == "edit":
                    source.write_bytes(edited)
                output, metrics = check(compiler, package, home, trace)
                if trace:
                    if output[0]:
                        raise AssertionError(output)
                    metrics = arithmetic(output[2])
                else:
                    compare("edit" if state == "edit" else "original", output)
                if state == "cold" and not any(home.glob("**/alunan/proofs-v1/*/*")):
                    raise AssertionError("cold check published no proof receipts")
                rows.append(dict(round=number, side=side, state=state, status=output[0], **metrics))

    if trace:
        return rows
    for side, compiler in compilers:
        last_home = work / f"{side}-{rounds}"
        for version, text in (("invalid", invalid), ("edit", edited)):
            source.write_bytes(text)
            warm, _ = check(compiler, package, last_home)
            compare(version, warm)
            clean = work / f"{side}-clean-{version}"
            clean.mkdir()
            replay, _ = check(compiler, package, clean)
            compare(version, replay)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path, nargs="?")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--rounds", type=int, default=5)
    mode.add_argument("--trace", action="store_true")
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    compilers = [("baseline", args.baseline.resolve())]
    if args.candidate:
        compilers.append(("candidate", args.candidate.resolve()))
    with tempfile.TemporaryDirectory() as work:
        rows = measure(Path(work), compilers, 1 if args.trace else args.rounds, args.trace)
    for row in rows:
        print(json.dumps(row))


if __name__ == "__main__":
    main()
