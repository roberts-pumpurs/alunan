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
ARGUMENT_BYTES = HERE / "fixtures/argument-bytes.alu"
INDEXED_SCAN = HERE / "fixtures/indexed-scan.alu"
BORROWED_SLICES = HERE / "fixtures/borrowed-slices.alu"
DYNAMIC_SLICES = HERE / "fixtures/dynamic-slices.alu"
ALUNAN = Path(os.environ["ALUNAN"]).resolve()
TARGET = ("--target", "aarch64-apple-darwin")
CLANG = ("clang", "-target", "arm64-apple-macosx11.0.0", "-O2")


def count_inputs(statuses):
    return {(b"x",) * count: status for count, status in statuses.items()}


def cases():
    (status,) = re.findall(
        r"^pub fn exitStatus\(.*?^}", TASKS.read_text(), re.MULTILINE | re.DOTALL
    )
    choose = CHOOSE.read_text()
    for n, expected in [(0, 0), (255, 255), (256, 2), (1 << 63, 2)]:
        expr = f"exitStatus({n})"
        if n > 255:
            expr = f"if {expr} == 2 {{ 2 }} else {{ 41 }}"
        yield f"exit-{n}", f"{status}\n\nfn main() -> Int {{ {expr} }}\n", {(): expected}
    yield "choose-7", choose, {(): 6}
    yield "choose-negative", choose.replace("choose(7)", "choose(-1)"), {(): 3}
    yield "choose-edited", choose.replace("{ 6 }", "{ 9 }"), {(): 9}

    # argv[0] adds one to the helper's input.
    main = f"{status}\n\nfn main(argv: &[Bytes]) -> Int"
    call = "exitStatus(argv.len())"
    yield "argv", f"{main} {{ {call} }}\n", count_inputs({
        0: 1, 1: 2, 253: 254, 254: 255, 255: 2, 256: 2,
    })
    # Observe the helper result before process exit maps out-of-range values to 2.
    yield "argv-compare", f"{main} {{ if {call} == 2 {{ 2 }} else {{ 41 }} }}\n", count_inputs({
        0: 41, 1: 2, 253: 41, 254: 41, 255: 2, 256: 2,
    })

    # examples/search/src/flags.alu rejects empty globs and a leading '!'.
    yield "argument-bytes", ARGUMENT_BYTES.read_text(), {
        (): 11,
        (b"",): 12,
        (b"!",): 13,
        (b"a",): 14,
        (b"!a",): 13,
        (b"a!",): 14,
        (b"!", b"a"): 13,
        (b"a", b"!"): 14,
        (b"~",): 14,
        (b"\x7f",): 15,
        (b"\x80",): 15,
        (b"\xff",): 15,
    }

    # src/library/find.alu returns the length when no byte matches.
    yield "indexed-scan", INDEXED_SCAN.read_text(), {
        (): 11,
        (b"",): 0,
        (b"abc",): 3,
        (b"=ab",): 0,
        (b"ab=",): 2,
        (b"a=b=c",): 1,
        (b"\x80\xff=\xfe",): 2,
        (b"a" * 16,): 16,
        (b"a" * 64,): 64,
        (b"a" * 254,): 254,
        (b"a" * 255,): 255,
        (b"a" * 256,): 41,
        (b"a" * 254 + b"=",): 254,
        (b"a" * 255 + b"=",): 255,
        (b"a" * 256 + b"=",): 41,
        (b"a" * 1024,): 41,
        (b"a" * 4096,): 41,
    }

    # task-command's checkName searches for '=' inside one environment entry.
    slices = BORROWED_SLICES.read_text()
    yield "borrowed-slices", slices, {
        (): 11,
        (b"",): 12,
        (b":A=B",): 12,
        (b":=abc",): 0,
        (b":A=B=",): 1,
        (b":\x80\xff=x",): 2,
        (b":KEY=value",): 3,
        (b":NAME",): 4,
        (b"=NAME",): 4,
        (b":NAMExx=value",): 4,
    }
    empty = slices.replace("data.len() < 5", "data.len() < 1").replace("[1..5]", "[1..1]")
    yield "borrowed-slices-empty", empty, {
        (b"",): 12,
        (b":",): 0,
        (b":KEY=value",): 0,
    }

    yield "dynamic-slices", DYNAMIC_SLICES.read_text(), {
        (): 11,
        (b"",): 0,
        (b"=value:",): 0,
        (b"KEY=value:later",): 3,
        (b"KE:Y=value",): 2,
        (b":KEY=",): 0,
        (b"KEY",): 3,
        (b"KEY:tail",): 3,
        (b"A=B=C:D",): 1,
        (b"\x80\xff=:\xfe",): 2,
        (b"\xff:\x80=",): 1,
        (b"x" * 255 + b"=:",): 255,
        (b"x" * 256 + b"=:",): 41,
    }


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
    dwarf = stage(
        "verify-dwarf", "llvm-dwarfdump", "--verify", out / "mask.o", stdout=out / "dwarf.txt"
    )
    link = stage("link-mlir", *CLANG, out / "mask.o", "-o", out / "mlir")
    return [obj, dwarf, link]


def cpu_seconds():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return usage.ru_utime + usage.ru_stime


def check(proc, status, argv):
    expected = (status, b"", b"")
    actual = (proc.returncode, proc.stdout, proc.stderr)
    if actual != expected:
        inputs = f"{len(argv)} user args" if all(arg == b"x" for arg in argv) else repr(argv)
        raise SystemExit(f"{proc.args[0]} with {inputs} returned {actual!r}, expected {expected!r}")
    return proc.returncode


def verify(command, expected, *, env=None):
    results = {}
    for argv, status in expected.items():
        proc = sp.run([*command, *argv], capture_output=True, env=env, check=False)
        results[argv] = check(proc, status, argv)
    return results


def sample(case, backend, argv, status):
    args = [*case["commands"][backend], *argv]
    cpu = cpu_seconds()
    start = time.perf_counter_ns()
    proc = sp.run(args, capture_output=True, check=False)
    wall_ns = time.perf_counter_ns() - start
    cpu_ns = round((cpu_seconds() - cpu) * 1e9)
    check(proc, status, argv)
    return {"backend": backend, "wall_ns": wall_ns, "cpu_ns": cpu_ns}


def references(out, program, expected):
    out.mkdir()
    source = out / "source.alu"
    source.write_text(program)
    commands = {"interpreter": [ALUNAN, "run", *TARGET, source, "--"], "c": [out / "c"]}
    # An interpreter run must not be able to invoke a native compiler.
    interpreter = verify(commands["interpreter"], expected, env=dict(os.environ, PATH=""))
    stages = build_c(out)
    c = verify(commands["c"], expected)
    return commands, stages, {"interpreter": interpreter, "c": c}


def main_instructions(obj):
    listing = output(
        "llvm-objdump", "--no-show-raw-insn", "--line-numbers", "--disassemble-symbols=_main", obj
    )
    _, body = listing.split("<_main>:\n")
    body = body.replace(str(obj.parent.absolute() / "source.alu"), "source.alu")
    return [" ".join(line.split()) for line in body.splitlines()]


def prepare(out, program, expected):
    commands, c, statuses = references(out, program, expected)
    mlir = build_mlir(out)
    commands["mlir"] = [out / "mlir"]
    statuses["mlir"] = verify(commands["mlir"], expected)
    return {
        "source_sha256": sha256(out / "source.alu"),
        "commands": commands,
        "inputs": {
            argv: {
                "expected": status,
                "verified": {name: codes[argv] for name, codes in statuses.items()},
                "pairs": [],
            }
            for argv, status in expected.items()
        },
        "build": {"c": c, "mlir": mlir},
        "bytes": {name: (out / name).stat().st_size for name in ("c.o", "c", "mask.o", "mlir")},
        "main": {name: main_instructions(out / name) for name in ("c.o", "mask.o")},
    }


def report_inputs(inputs):
    rows = []
    for argv, run in inputs.items():
        row = {"user_args": len(argv)}
        if any(arg != b"x" for arg in argv):
            row["argv_hex"] = [arg.hex() for arg in argv]
        rows.append({**row, **run})
    return rows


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
    tools = ("clang", "mlir-opt", "mlir-translate", "opt", "llc", "llvm-objdump", "llvm-dwarfdump")
    inputs = (
        TASKS, CHOOSE, ARGUMENT_BYTES, INDEXED_SCAN, BORROWED_SLICES, DYNAMIC_SLICES,
        HERE / "bench.py", HERE / "lower.py",
        HERE.parent / "checked_ir.py", HERE.parent / "object.py",
    )
    report = {
        "version": 3,
        "command": ["python3", "-B", HERE / "bench.py", out, "--pairs", str(args.pairs)],
        "revision": output("git", "rev-parse", "HEAD"),
        "alunan_sha256": sha256(ALUNAN),
        "host": platform.platform(),
        "cpu": output("sysctl", "-n", "machdep.cpu.brand_string"),
        "cpu_count": os.cpu_count(),
        "python": platform.python_version(),
        "versions": {tool: output(tool, "--version").splitlines()[:2] for tool in tools},
        "sha256": {str(p): sha256(p) for p in inputs},
        "method": "Run the interpreter with empty PATH, then build C and MLIR once per source "
                  "with default proof settings. Append each argv_hex entry as raw bytes, "
                  "or 'x' user_args times when argv_hex is absent. "
                  "argv.len() includes the program name. Check every engine against expected "
                  "status and empty stdout and stderr before sampling. Recheck each sample. "
                  "object.py includes inspection and all nested steps. "
                  "Each pair lists two fresh processes in launch order. CPU sums child user "
                  "and system time. Wall time includes startup, output capture and exit.",
        "limits": "The fixed scalar inputs permit constant folding. These are process timings only. "
                  "Filesystem caches are uncontrolled. No allocation or peak memory data.",
        "pairs_per_input": args.pairs,
        "cases": {name: prepare(out / name, source, expected) for name, source, expected in cases()},
    }
    report["load"] = os.getloadavg()
    for i in range(args.pairs):
        order = ("mlir", "c") if i % 2 else ("c", "mlir")
        for case in report["cases"].values():
            for argv, run in case["inputs"].items():
                pair = [sample(case, backend, argv, run["expected"]) for backend in order]
                run["pairs"].append(pair)
    for case in report["cases"].values():
        case["inputs"] = report_inputs(case["inputs"])
    data = json.dumps(report, indent=1, default=lambda p: "$ALUNAN" if p == ALUNAN else str(p))
    (out / "report.json").write_text(data + "\n")


if __name__ == "__main__":
    main()
