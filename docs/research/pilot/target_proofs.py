"""Compare release compilers on identical inputs with a new proof cache per check."""

import os
import subprocess as sp
import sys
import tempfile
from pathlib import Path
from statistics import median
from time import perf_counter_ns

ROOT = Path(__file__).resolve().parents[3]
CASES = [
    ("tests/programs/split-result-import.alu", 0),
    ("tests/programs/split-result.alu", 0),
    ("tests/programs/fixed-width.alu", 0),
    ("tests/programs/loop-progress.alu", 0),
    ("examples/grep.alu", 0),
    ("tests/programs/fixed-width-overflow.alu", 2),
    ("tests/programs/pending-close-index.alu", 2),
]


def check(compiler, file, status, trace=False):
    with tempfile.TemporaryDirectory() as home:
        command = [compiler, "check", file]
        if trace:
            command.append("--trace")
        start = perf_counter_ns()
        process = sp.run(command, env=dict(os.environ, HOME=home), capture_output=True)
        elapsed = (perf_counter_ns() - start) / 1e6
        if process.returncode != status or process.stdout:
            raise RuntimeError((command, process.returncode, process.stderr))
        return elapsed, process.stderr


def compare(compilers):
    for case, status in CASES:
        file = ROOT / case
        times = {c: [] for c in compilers}
        counts = {}
        for compiler in compilers:
            _, trace = check(compiler, file, status, True)
            counts[compiler] = sum(line.startswith(b"proof ") for line in trace.splitlines())
        reference = None
        for i in range(7):
            for compiler in compilers[i % len(compilers):] + compilers[:i % len(compilers)]:
                ms, diagnostics = check(compiler, file, status)
                if reference is None:
                    reference = diagnostics
                if diagnostics != reference:
                    raise RuntimeError((case, compiler, reference, diagnostics))
                times[compiler].append(ms)
        print(file.name, *((round(median(times[c]), 2), counts[c]) for c in compilers), flush=True)


def compare_corpus(compilers):
    manifest = ROOT / "tests/programs/rejections.txt"
    invalid = {line.split()[0] for line in manifest.read_text().splitlines()}
    files = sorted((ROOT / "examples").glob("*.alu")) + sorted(manifest.parent.glob("*.alu"))
    for file in files:
        status = 2 if file.name in invalid else 0
        outputs = [check(compiler, file, status)[1] for compiler in compilers]
        if len(set(outputs)) != 1:
            raise RuntimeError((file, outputs))
    print(len(files), "identical check results")


if __name__ == "__main__":
    if sys.argv[1:2] == ["--corpus"]:
        if len(sys.argv) < 4:
            raise SystemExit("pass at least two compilers after --corpus")
        compare_corpus(sys.argv[2:])
    else:
        compare(sys.argv[1:] or [ROOT / "target/release/alunan"])
