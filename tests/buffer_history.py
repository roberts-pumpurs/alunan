"""Check the buffer history theorem and mutations with Lean 4.36.0."""

import json
import os
import tempfile
from pathlib import Path

from lean import LIB, execute

MUTATIONS = [
    ("overflow", "growStep", "if required ≥ 2^bits", "if required > 2^bits"),
    ("refusal", "growStep", "if !success then return .resume failed",
     "if !success then return .resume (failed.store x (.buffer ⟨0, 0, []⟩))"),
    ("prefix", "growStep", "b.bytes ++ xs", "xs ++ b.bytes"),
    ("request reuse", "growStep", "let request := 1 +", "let request := 0 +"),
    ("replacement release", "growStep", ".growth capacity true b.live",
     ".growth capacity true none"),
    ("clear", "clearStep", "next.store x (.buffer {b with bytes := []})",
     "next.store x (.buffer b)"),
    ("cleanup release", "freeStep", ".cleanup b.live", ".cleanup none"),
]


def check(work):
    if "version 4.36.0," not in execute("lean", "--version"):
        raise RuntimeError("select leanprover/lean4:v4.36.0")
    os.environ["LEAN_PATH"] = str(work)
    machine = (LIB / "Alunan.lean").read_text()
    proof = (LIB / "BufferHistory.lean").read_text()
    (work / "Ownership.lean").write_text(machine + proof)
    execute("lean", "-DwarningAsError=true", "-o", "Ownership.olean", "Ownership.lean", cwd=work)
    execute("lean", "-o", work / "Audit.olean", "Audit.lean", cwd=LIB)
    names = ["empty", "clearStep", "growStep", "freeStep", "freshRequest", "preserve", "cleanup"]
    (work / "Check.lean").write_text("import Audit\nimport Ownership\n" + "".join(
        f"#audit_proof Alunan.V3.BufferHistory.{name}\n" for name in names))
    print(execute("lean", "Check.lean", cwd=work).strip())

    for label, theorem, before, after in MUTATIONS:
        if machine.count(before) != 1:
            raise AssertionError(f"expected one occurrence of {before}")
        source = machine.replace(before, after) + proof
        (work / "Mutation.lean").write_text(source)
        output = execute("lean", "--json", "Mutation.lean", cwd=work, status=1)
        start = source.index(f"theorem {theorem} ")
        end = source.index("\n\n", start)
        lines = range(source.count("\n", 0, start) + 1, source.count("\n", 0, end) + 2)
        errors = [e for e in map(json.loads, output.splitlines()) if e["severity"] == "error"]
        if not errors or any(e["pos"]["line"] not in lines for e in errors):
            raise AssertionError(f"expected failure in {theorem}\n{output}")
        print(f"{theorem} rejected the {label} mutation")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(Path(directory))
