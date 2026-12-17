"""Prove ordinary functions, then make the checked graph underflow on one branch."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
ALUNAN = ROOT / "target/debug/alunan"
SOURCE = ROOT / "tests/programs/obligations.alu"


def prove(item, *options, status=0):
    result = subprocess.run(
        [ALUNAN, "prove-lean", "--item", item, *options, SOURCE],
        capture_output=True, text=True,
    )
    assert result.returncode == status, result.stderr
    if status == 0:
        assert f"proved Obligations.total for {item}" in result.stderr, result.stderr
        assert "sorryAx" not in result.stderr
    return result


def lean(*args, status=0):
    result = subprocess.run(
        ["lean", *args], cwd=work, capture_output=True, text=True,
        env={**os.environ, "LEAN_PATH": str(work)},
    )
    assert result.returncode == status, result.stdout + result.stderr
    return result.stdout


with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    source = prove("distance").stdout
    graph = subprocess.check_output(
        [ALUNAN, "dump-lean", "--item", "distance", SOURCE], text=True,
    )
    shutil.copyfile(ROOT / "verification/Alunan.lean", work / "Alunan.lean")
    lean("-o", "Alunan.olean", "Alunan.lean")
    (work / "Obligations.lean").write_text(source)
    (work / "Subject.lean").write_text(graph.replace(".binary .lt ", ".binary .gt "))
    lean("-o", "Subject.olean", "Subject.lean")
    failure = lean("Obligations.lean", status=1)
    assert "unsolved goals" in failure and "x0" in failure and "x1" in failure, failure
    print("Lean rejected subtraction on the wrong branch and showed the input hypotheses")

prove("advance", "--target", "wasm32-wasip2")
prove("first")
loop = prove("count", status=2)
for expected in ["open obligation for count", "obligations.alu", "-- exit", "unsolved goals", "∃ fuel"]:
    assert expected in loop.stderr, loop.stderr
assert "theorem total" in loop.stdout and "sorry" not in loop.stdout
print("Proved two calls at wasm32 width and a guarded byte read. The loop needs an invariant.")
