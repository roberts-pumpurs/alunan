"""Check the v1 decoder traces and audit the recovery theorems with Lean 4.36.0."""

import os
import tempfile
from pathlib import Path

from lean import ALUNAN, LIB, ROOT, execute
from store_trace import HISTORY, capture

LEAN = os.environ.get("LEAN", "lean")


def operations(batch):
    return "[" + ", ".join(
        f".delete {list(key)}" if value is None else f".put {list(key)} {list(value)}"
        for key, value in batch
    ) + "]"


def trace_term(observed):
    frames, read_stop, end, stop = observed
    steps = ", ".join(f"({offset}, {operations(batch)})" for offset, batch in frames)
    return f"⟨[{steps}], .«{read_stop}», {end}, .«{stop}»⟩"


def claim(size, damage, observed, expected):
    fault = "none" if damage is None else f"(some {damage})"
    return (
        f"example : (List.range {len(expected)}).map (fun ack => "
        f"accepts history ack {size} {fault} {trace_term(observed)}) = "
        f"{str(expected).lower()} := by decide +kernel"
    )


def replay(work, records, mutant):
    batches = ", ".join(map(operations, HISTORY))
    source = [
        "import StoreRecovery",
        "open StoreRecovery",
        f"def history : List (List Op) := [{batches}]",
    ]
    counts = range(len(HISTORY) + 1)
    for size, damage, observed, intact in records:
        source.append(claim(size, damage, observed, [ack <= intact for ack in counts]))
    size, changed = mutant
    source.append(claim(size, None, changed, [False] * len(counts)))
    (work / "Replay.lean").write_text("\n".join(source) + "\n")
    execute(LEAN, "-DwarningAsError=true", "Replay.lean", cwd=work)
    print(f"Both engines agreed on {len(records)} traces. Lean checked each at "
          f"{len(counts)} acknowledgement counts and rejected the compiled mutation.")


def check(work, compiler):
    if "version 4.36.0," not in execute(LEAN, "--version"):
        raise RuntimeError("select leanprover/lean4:v4.36.0")
    os.environ["LEAN_PATH"] = str(work)
    for module in ("Audit", "StoreRecovery"):
        execute(LEAN, "-DwarningAsError=true", "-o", work / f"{module}.olean",
                f"{module}.lean", cwd=LIB)
    (work / "Check.lean").write_text(
        "import Audit\nimport StoreRecovery\n"
        "#audit_proof StoreRecovery.transitions\n"
        "#audit_proof StoreRecovery.atomicRecovery\n"
        "#audit_proof StoreRecovery.acknowledgedPrefix\n"
    )
    print(execute(LEAN, "Check.lean", cwd=work).strip())
    replay(work, *capture(compiler, work))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=ROOT) as directory:
        check(Path(directory), Path(os.environ.get("ALUNAN", ALUNAN)).resolve())
