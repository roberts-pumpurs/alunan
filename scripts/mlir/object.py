"""Run python3 scripts/mlir/object.py mask.mlir OUT with LLVM 21.1.8 on PATH."""

import json
import subprocess
import sys
import time
from pathlib import Path


def run(stage, *args, data=b"", expected_status=0):
    command = list(map(str, args))
    start = time.perf_counter_ns()
    result = subprocess.run(command, input=data, stdout=subprocess.PIPE, check=False)
    elapsed = time.perf_counter_ns() - start
    record = {"stage": stage, "wall_ns": elapsed, "command": command, "status": result.returncode}
    print(json.dumps(record), flush=True)
    if result.returncode != expected_status:
        raise SystemExit(f"{stage} returned {result.returncode}, expected {expected_status}")
    return result.stdout


def build(source, out):
    out.mkdir(parents=True, exist_ok=True)
    obj = out / "mask.o"
    obj.unlink(missing_ok=True)
    cf = out / "mask.cf.mlir"
    dialect = out / "mask.llvm.mlir"
    ir = out / "mask.ll"
    optimized = out / "mask.opt.ll"
    mlir = ("mlir-opt", "--verify-each", "--mlir-print-debuginfo")
    run("control-flow", *mlir, "--convert-scf-to-cf", source, "-o", cf)
    run(
        "llvm-dialect", *mlir,
        "--convert-vector-to-llvm=use-vector-alignment=false",
        "--convert-arith-to-llvm",
        "--finalize-memref-to-llvm",
        "--convert-func-to-llvm",
        "--convert-cf-to-llvm",
        "--reconcile-unrealized-casts",
        "--ensure-debug-info-scope-on-llvm-func",
        cf, "-o", dialect,
    )
    run("translate", "mlir-translate", "--mlir-to-llvmir", dialect, "-o", ir)
    run(
        "optimize", "opt", "-mtriple=arm64-apple-macosx11.0.0",
        "-passes=verify,default<O2>,verify", "-S", ir, "-o", optimized,
    )
    run("object", "llc", "-O2", "-filetype=obj", optimized, "-o", obj)
    listing = run("inspect", "llvm-objdump", "--syms", "-d", "--line-numbers", obj)
    (out / "mask.asm").write_bytes(listing)


if __name__ == "__main__":
    source, output = sys.argv[1:]
    build(Path(source), Path(output))
