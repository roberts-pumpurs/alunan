"""Measure standalone examples and locked callers with the same checked sources."""

import argparse
import hashlib
import json
import os
import platform
import shutil
import statistics
import subprocess as sp
import time
from pathlib import Path

import bench
import stdio


def workloads():
    # 8 MiB. A match every 256 lines keeps output small enough to check each byte.
    miss = b"x" * 127 + b"\n"
    hit = b"x" * 124 + b"ark\n"
    data = (miss * 255 + hit) * 256
    for name in ("grep", "line", "stream", "capture"):
        yield (
            name,
            Path(f"examples/{name}.alu"),
            ["ark"],
            data,
            b"" if name == "capture" else hit * 256,
        )
    for name in (
        "base64",
        "handshake-digest",
        "byte-fields",
        "search-filters",
        "task-graph",
    ):
        args = {
            "search-filters": ["src/sub/test1.alu", "file", "src/**/test?.alu"],
            "task-graph": [
                "build check;check",
                ">check",
                "+check",
                ">build",
                "+build",
                "done",
            ],
        }.get(name, [])
        yield name, Path("examples") / name / "tests/caller", args, b"", b""


def build_c(source, out):
    out.mkdir(parents=True)
    program = out / "reference"
    generated = out / "generated.c"
    generated.write_text(stdio.dump(source, "dump-c"))
    sp.run([*bench.CLANG, "-std=c11", generated, "-o", program], check=True)
    return program


def build_compiler(source, out, backend):
    out.mkdir(parents=True)
    program = out.resolve() / "program"
    cmd = [bench.ALUNAN, "build", "--backend", backend, "-o", program]
    # Give each timed build empty proof and executable caches.
    env = dict(os.environ, HOME=out.resolve(), XDG_CACHE_HOME=out.resolve() / "cache")
    if source.is_dir():
        sp.run([*cmd, "--locked"], cwd=source, env=env, check=True)
    else:
        sp.run([*cmd, source], env=env, check=True)
    return program


def measure(name, source, args, data, expected, out, compiler):
    out.mkdir()
    stdin = out / "input"
    stdin.write_bytes(data)
    binaries = {}
    builds = {}
    candidate = compiler or "mlir"
    for backend, build in (("c", build_c), (candidate, stdio.build)):
        start = time.perf_counter_ns()
        if compiler:
            binaries[backend] = build_compiler(source, out / backend, backend)
        else:
            binaries[backend] = build(source, out / backend)
        builds[backend] = time.perf_counter_ns() - start

    graph = out / candidate / "checked.dump"
    if compiler:
        graph = out / candidate / ("program.ll" if compiler == "llvm" else "program.mlir")
        graph.write_text(stdio.dump(source, "dump-" + candidate))
        (out / "c/generated.c").write_text(stdio.dump(source, "dump-c"))

    def launch(backend):
        with stdin.open("rb") as stream:
            cpu = bench.cpu_seconds()
            start = time.perf_counter_ns()
            p = sp.run(
                [binaries[backend], *args],
                stdin=stream,
                capture_output=True,
                check=False,
                timeout=30,
            )
            wall_ns = time.perf_counter_ns() - start
            cpu_ns = round((bench.cpu_seconds() - cpu) * 1e9)
        if p.returncode or p.stdout != expected or p.stderr:
            raise SystemExit(
                f"{name} {backend} failed: {p.returncode}, {p.stdout[:80]!r}, {p.stderr[:80]!r}"
            )
        return {"backend": backend, "wall_ns": wall_ns, "cpu_ns": cpu_ns}

    launch("c")
    launch(candidate)
    pairs = [
        [launch(b) for b in ((candidate, "c") if i % 2 else ("c", candidate))]
        for i in range(10)
    ]
    for b in binaries:
        times = [
            s["wall_ns"] / 1e6 for pair in pairs for s in pair if s["backend"] == b
        ]
        print(
            name,
            b,
            "wall ms min/median/max",
            min(times),
            statistics.median(times),
            max(times),
        )
    return {
        "source": str(source),
        "args": args,
        "stdin_bytes": len(data),
        "stdin_sha256": bench.sha256(stdin),
        "stdout_sha256": hashlib.sha256(expected).hexdigest(),
        "graph_sha256": bench.sha256(graph),
        "executable_sha256": {b: bench.sha256(p) for b, p in binaries.items()},
        "c_sha256": bench.sha256(out / "c/generated.c"),
        "build_ns": builds,
        "bytes": {b: p.stat().st_size for b, p in binaries.items()},
        "pairs": pairs,
    }


def main(out, compiler):
    out.mkdir(parents=True)
    tools = ("llvm-link", "opt", "llc")
    if compiler == "mlir":
        tools = ("alunan-opt", "mlir-translate", *tools)
    elif not compiler:
        tools = ("clang", "mlir-opt", "mlir-translate", "opt", "llc", "llvm-dwarfdump")
    report = {
        "version": 1,
        "driver": "alunan build" if compiler else "stdio.py",
        "revision": bench.output("git", "rev-parse", "HEAD"),
        "host": platform.platform(),
        "cpu": bench.output("sysctl", "-n", "machdep.cpu.brand_string"),
        "cpu_count": os.cpu_count(),
        "load": os.getloadavg(),
        "alunan_sha256": bench.sha256(bench.ALUNAN),
        "versions": {
            t: bench.output(t, "--version").splitlines()[:2]
            for t in tools
        },
        "method": "One build per backend, C first. Verify both processes before timing. "
        "Ten alternating pairs, each a fresh process with file stdin. "
        "Require exit 0, exact stdout and empty stderr on every run. "
        "Build includes checking and linking. Uncontrolled filesystem caches.",
        "cases": {
            name: measure(name, source, args, data, expected, out / name, compiler)
            for name, source, args, data, expected in workloads()
        },
    }
    if compiler == "mlir":
        report["alunan_opt_sha256"] = bench.sha256(Path(shutil.which("alunan-opt")))
    if compiler:
        report["versions"]["clang"] = bench.output(
            "xcrun", "clang", "--version"
        ).splitlines()[:2]
    (out / "report.json").write_text(json.dumps(report, indent=1) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--compiler", action="store_const", const="mlir", help="compare the MLIR compiler with C")
    mode.add_argument("--llvm", dest="compiler", action="store_const", const="llvm",
                      help="compare direct LLVM objects with C")
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    main(args.out, args.compiler)
