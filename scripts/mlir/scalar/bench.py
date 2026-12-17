"""Run ALUNAN=... python3 -B scripts/mlir/scalar/bench.py target/scalar on arm64 macOS."""

import argparse
import hashlib
import json
import os
import platform
import re
import resource
import subprocess as sp
import time
from contextlib import ExitStack
from pathlib import Path

HERE = Path("scripts/mlir/scalar")
TASKS = Path("examples/tasks/src/lib.alu")
CHOOSE = HERE / "fixtures/choose.alu"
ALUNAN = Path(os.environ["ALUNAN"]).resolve()
TARGET = ("--target", "aarch64-apple-darwin")
CLANG = ("clang", "-target", "arm64-apple-macosx11.0.0", "-O2")


def cases():
    (status,) = re.findall(
        r"^pub fn exitStatus\(.*?^}", TASKS.read_text(), re.MULTILINE | re.DOTALL
    )
    choose = CHOOSE.read_text()
    for n, expected in [(0, 0), (255, 255), (256, 2), (1 << 63, 2)]:
        expr = f"exitStatus({n})"
        if n > 255:
            expr = f"if {expr} == 2 {{ 2 }} else {{ 41 }}"
        yield f"exit-{n}", f"{status}\n\nfn main() -> Int {{ {expr} }}\n", expected
    yield "choose-7", choose, 6
    yield "choose-negative", choose.replace("choose(7)", "choose(-1)"), 3
    yield "choose-edited", choose.replace("{ 6 }", "{ 9 }"), 9


def stage(name, *args, stdin=None, stdout=None):
    record = {"stage": name, "command": args}
    with ExitStack() as files:
        streams = {}
        for key, path, mode in [("stdin", stdin, "rb"), ("stdout", stdout, "wb")]:
            if path:
                streams[key] = files.enter_context(path.open(mode))
                record[key] = str(path)
        start = time.perf_counter_ns()
        sp.run(args, check=True, **streams)
        record["wall_ns"] = time.perf_counter_ns() - start
    return record


def build_c(out):
    c = out / "generated.c"
    obj = out / "c.o"
    return [
        stage("dump-c", ALUNAN, "dump-c", *TARGET, out / "source.alu", stdout=c),
        stage("compile-c", *CLANG, "-std=c11", "-c", c, "-o", obj),
        stage("link-c", *CLANG, obj, "-o", out / "c"),
    ]


def build_mlir(out):
    source = out / "source.alu"
    dump = out / "checked.dump"
    mlir = out / "scalar.mlir"
    graph = stage("dump-ir", ALUNAN, "dump-ir", *TARGET, source, stdout=dump)
    lower = stage("lower", "python3", "-B", HERE / "lower.py", source, stdin=dump, stdout=mlir)
    return [graph, lower, *link_mlir(out)]


def link_mlir(out):
    log = out / "object.jsonl"
    mlir = out / "scalar.mlir"
    obj = stage("object.py", "python3", "-B", HERE.parent / "object.py", mlir, out, stdout=log)
    obj["steps"] = [json.loads(line) for line in log.read_text().splitlines()]
    link = stage("link-mlir", *CLANG, out / "mask.o", "-o", out / "mlir")
    return [obj, link]


def cpu_seconds():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return usage.ru_utime + usage.ru_stime


def check(proc, expected):
    actual = (proc.returncode, proc.stdout, proc.stderr)
    if actual != expected:
        raise SystemExit(f"{proc.args} returned {actual!r}, expected {expected!r}")
    return actual


def sample(case, backend):
    command = case["verified"][backend]
    cpu = cpu_seconds()
    start = time.perf_counter_ns()
    proc = sp.run(command, capture_output=True, check=False)
    wall_ns = time.perf_counter_ns() - start
    cpu_ns = round((cpu_seconds() - cpu) * 1e9)
    check(proc, (case["expected"]["status"], b"", b""))
    return {"backend": backend, "wall_ns": wall_ns, "cpu_ns": cpu_ns}


def references(out, program, status):
    out.mkdir()
    source = out / "source.alu"
    source.write_text(program)
    commands = {"interpreter": [ALUNAN, "run", *TARGET, source], "c": [out / "c"]}
    result = sp.run(commands["interpreter"], capture_output=True, check=False)
    reference = check(result, (status, b"", b""))
    stages = build_c(out)
    check(sp.run(commands["c"], capture_output=True, check=False), reference)
    return commands, stages, reference


def prepare(out, program, status):
    commands, c, reference = references(out, program, status)
    mlir = build_mlir(out)
    commands["mlir"] = [out / "mlir"]
    check(sp.run(commands["mlir"], capture_output=True, check=False), reference)
    return {
        "source_sha256": sha256(out / "source.alu"),
        "expected": {"status": status, "stdout": "", "stderr": ""},
        "verified": commands,
        "build": {"c": c, "mlir": mlir},
        "bytes": {name: (out / name).stat().st_size for name in ("c.o", "c", "mask.o", "mlir")},
        "pairs": [],
    }


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def output(*args):
    return sp.check_output(args, text=True).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path, help="Fresh output directory")
    parser.add_argument("--pairs", type=int, default=6)
    args = parser.parse_args()
    if args.pairs < 1:
        parser.error("--pairs must be positive")
    out = Path(os.path.relpath(args.out))
    out.mkdir(parents=True)
    tools = ("clang", "mlir-opt", "mlir-translate", "opt", "llc", "llvm-objdump")
    inputs = (
        TASKS, CHOOSE, HERE / "bench.py", HERE / "lower.py",
        HERE.parent / "checked_ir.py", HERE.parent / "object.py",
    )
    report = {
        "version": 1,
        "command": ["python3", "-B", HERE / "bench.py", out, "--pairs", str(args.pairs)],
        "revision": output("git", "rev-parse", "HEAD"),
        "alunan_sha256": sha256(ALUNAN),
        "host": platform.platform(),
        "cpu": output("sysctl", "-n", "machdep.cpu.brand_string"),
        "cpu_count": os.cpu_count(),
        "python": platform.python_version(),
        "versions": {tool: output(tool, "--version").splitlines()[:2] for tool in tools},
        "sha256": {str(p): sha256(p) for p in inputs},
        "method": "Each case runs the interpreter first, then builds C and MLIR once each "
                  "with default proof settings. object.py includes inspection and all nested steps. "
                  "All statuses and streams must match before and during sampling. "
                  "Each pair lists two fresh processes in launch order. CPU sums child user "
                  "and system time. Wall time includes startup, output capture and exit.",
        "limits": "Fixed inputs permit constant folding. These are process timings only. "
                  "Filesystem caches are uncontrolled. No allocation or peak memory data.",
        "pairs_per_case": args.pairs,
        "cases": {name: prepare(out / name, source, status) for name, source, status in cases()},
    }
    report["load"] = os.getloadavg()
    for i in range(args.pairs):
        order = ("mlir", "c") if i % 2 else ("c", "mlir")
        for case in report["cases"].values():
            case["pairs"].append([sample(case, backend) for backend in order])
    data = json.dumps(report, indent=2, default=lambda p: "$ALUNAN" if p == ALUNAN else str(p))
    (out / "report.json").write_text(data + "\n")


if __name__ == "__main__":
    main()
