"""Check the four-byte mask on arm64 macOS. See ADR 1302."""

import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

from graphs import check_mutations, extract

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
MLIR = ROOT / "scripts/mlir"
LEAN = os.environ.get("LEAN", "lean")
PYTHON = (sys.executable, "-B")


def run(*args, data=b"", cwd=ROOT, status=0):
    result = subprocess.run(args, cwd=cwd, input=data, stdout=subprocess.PIPE, check=False)
    if result.returncode != status:
        raise RuntimeError(f"{args} returned {result.returncode}, expected {status}\n"
                           f"{result.stdout.decode(errors='replace')}")
    return result.stdout


def instantiate(lanes):
    proof = (HERE / "Mask.lean").read_text()
    source, count = re.subn(r"(?m)^def shuffle : List Nat := .*$",
                            f"def shuffle : List Nat := {lanes}", proof)
    if count != 1:
        raise AssertionError("expected one shuffle definition")
    return source


def audit(work, lanes):
    (work / "Mask.lean").write_text(instantiate(lanes))
    for module, directory in [("Mask", work), ("Audit", ROOT / "verification")]:
        run(LEAN, "-DwarningAsError=true", "-o", work / f"{module}.olean",
            f"{module}.lean", cwd=directory)
    (work / "Check.lean").write_text(
        "import Audit\nimport Mask\n"
        "#audit_proof Mask.correspondence\n"
        "#audit_proof Mask.coverage\n"
        "#audit_proof Mask.checked_phase\n"
        "#audit_proof Mask.shuffle_bounds\n"
        "#audit_proof Mask.shuffle_phase\n"
        "#audit_proof Mask.split_length\n"
        "#audit_proof Mask.vector_bounds\n"
        "#audit_proof Mask.tail_bounds\n"
        "#audit_proof Mask.split_call\n"
    )
    print(run(LEAN, "Check.lean", cwd=work).decode().strip())


def reject_lane(work, lanes):
    (work / "Mutation.lean").write_text(instantiate(lanes))
    errors = run(LEAN, "Mutation.lean", cwd=work, status=1).decode()
    if "shuffleIndex lane" not in errors or "is false" not in errors:
        raise AssertionError(f"expected a false shuffle claim\n{errors}")


def probe(out, mlir):
    source = out / "mask.mlir"
    source.write_text(mlir)
    run(*PYTHON, MLIR / "object.py", source, out)
    binary = out / "probe"
    run("clang", "-arch", "arm64", "-mmacosx-version-min=11.0", HERE / "probe.c",
        out / "mask.o", "-o", binary)
    return run(binary)


def check(work):
    if b"version 4.36.0," not in run(LEAN, "--version"):
        raise RuntimeError("select leanprover/lean4:v4.36.0")
    dump = run(os.environ["ALUNAN"], "dump-ir", "tests/library/codecs.alu")
    mlir = run(*PYTHON, MLIR / "lower.py", data=dump).decode()
    graph = dump.decode()
    lanes = extract(graph, mlir)
    check_mutations(graph, mlir)
    audit(work, lanes)

    original = probe(work, mlir)
    report = run(*PYTHON, MLIR / "check.py", work)
    print(report.decode().splitlines()[-1])

    changed = mlir.replace(f"vector.shuffle %k, %k [{lanes[0]},", "vector.shuffle %k, %k [1,", 1)
    mutant = extract(graph, changed)
    if mutant != [1, *lanes[1:]]:
        raise AssertionError("expected only lane zero to change")
    reject_lane(work, mutant)
    other = work / "mutant"
    other.mkdir()
    wrong = probe(other, changed)
    key = bytes.fromhex("37 fa 21 3d")
    payload = bytes(17)
    frame = len(payload).to_bytes(2, "big") + key + payload
    run(work / "reference", data=frame + original)
    run(work / "reference", data=frame + wrong, status=7)
    if original != (key * 4 + key[:1]) or wrong != key[1:2] + original[1:]:
        raise AssertionError("expected only byte zero to select key byte one")
    print("Both probes exited 0. Lean and the C reference rejected the changed first lane.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        os.environ.update(HOME=directory, TMPDIR=directory, LEAN_PATH=directory,
                          XDG_CACHE_HOME=directory, CLANG_MODULE_CACHE_PATH=directory + "/modules")
        check(Path(directory))
