"""Build the checked four-byte mask from the repository root."""

import os
import sys
from pathlib import Path

sys.dont_write_bytecode = True
from object import build, run

if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: python3 scripts/mlir/build.py OUTDIR")
    tools = Path("target/mlir-21.1.8/bin").resolve()
    for tool in ("mlir-opt", "mlir-translate", "opt", "llc", "llvm-objdump"):
        if not os.access(tools / tool, os.X_OK):
            sys.exit("run sh scripts/mlir/toolchain.sh first")
    os.environ["PATH"] = f"{tools}:{os.environ['PATH']}"
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    (out / "mask.o").unlink(missing_ok=True)
    graph = run("dump-ir", os.environ["ALUNAN"], "dump-ir", "tests/library/codecs.alu")
    (out / "checked.dump").write_bytes(graph)
    lower = Path(__file__).with_name("lower.py")
    mlir = out / "mask.mlir"
    mlir.write_bytes(run("lower", sys.executable, "-B", lower, data=graph))
    build(mlir, out)
