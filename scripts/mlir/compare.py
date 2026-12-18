"""Run both paired comparisons from the checkout root on arm64 macOS."""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

from checked_ir import darwin_arm64_graph
from lower import NAME

HERE = Path("scripts/mlir")
MASK = Path("scripts/masking/mask.alu")


def helper(dump):
    graph = darwin_arm64_graph(dump)
    definitions = re.split(r"(?m)(?=^fn )", graph)
    # The function number depends on the other definitions in each program.
    prefix = rf"^fn {NAME}#[0-9]+"
    match, = [fn for fn in definitions if re.match(prefix, fn)]
    return re.sub(prefix, f"fn {NAME}", match).rstrip()


def verify_helper(codec, mask):
    if helper(codec) != helper(mask):
        raise ValueError("the codec and masking benchmark select different xorCycle definitions")


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def revision():
    return subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()


def compare(out):
    compiler = Path(os.environ["ALUNAN"]).resolve(strict=True)
    commit = revision()
    digest = sha256(compiler)
    source = sha256(MASK)
    out.mkdir(parents=True)
    tools = Path("target/mlir-21.1.8/bin").resolve()
    os.environ.update(ALUNAN=str(compiler), HOME=str(out), TMPDIR=str(out),
                      CLANG_MODULE_CACHE_PATH=str(out / "modules"), PATH=f"{tools}:{os.environ['PATH']}")

    def run(script, *args, stdout=None):
        subprocess.run([sys.executable, "-B", script, *args], stdout=stdout, check=True)

    kernel = out / "kernel"
    with (out / "build.jsonl").open("w") as log:
        run(HERE / "build.py", kernel, stdout=log)
    dump = subprocess.check_output([compiler, "dump-ir", MASK], text=True)
    (out / "caller.dump").write_text(dump)
    verify_helper((kernel / "checked.dump").read_text(), dump)
    with (out / "check.jsonl").open("w") as log:
        run(HERE / "check.py", kernel, stdout=log)

    obj = kernel / "mask.o"
    inputs = {str(compiler): digest, str(MASK): source, str(obj): sha256(obj)}
    run(MASK.parent / "bench.py", compiler, "--output", out / "mask", "--mlir", obj)
    run(HERE / "scalar/bench.py", out / "scalar")
    mask = json.loads((out / "mask/results.json").read_text())
    scalar = json.loads((out / "scalar/report.json").read_text())
    if not commit == mask["revision"] == scalar["revision"] == revision():
        raise ValueError("checkout changed during the comparison")
    if not digest == scalar["alunan_sha256"] == sha256(compiler) or not inputs.items() <= mask["sha256"].items():
        raise ValueError("benchmark compiler, masking caller or MLIR object changed")

    rows = [row for case in scalar["cases"].values() for row in case["inputs"]]
    print(f"{len(rows)} scalar inputs, {sum(len(pair) for row in rows for pair in row['pairs'])} launches")
    print(f"{len(mask['samples'])} masking samples")
    print(f"Verified both comparisons at {commit} with compiler {digest}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path, help="New directory for both sets of results")
    compare(parser.parse_args().out.resolve())
