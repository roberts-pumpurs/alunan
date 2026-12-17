"""Check the full receiver range and the outstanding loop obligation."""

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ALUNAN = ROOT / "target/debug/alunan"
SOURCE = ROOT / "tests/programs/fallible-finite-cursor.alu"
TARGETS = {64: [], 32: ["--target", "wasm32-wasip2"]}


def lean(*args, status=0):
    result = subprocess.run(
        ["lean", *args], cwd=work, capture_output=True, text=True, check=False,
        env={**os.environ, "LEAN_PATH": str(work)},
    )
    assert result.returncode == status, result.stdout + result.stderr
    return result.stdout


def subject(graph):
    (work / "Subject.lean").write_text(graph)
    lean("-o", "Subject.olean", "Subject.lean")


def prove(item, source, options=()):
    result = subprocess.run(
        [ALUNAN, "prove-lean", "--item", item, *options, source],
        capture_output=True, text=True, check=False,
    )
    assert result.returncode == 0, result.stderr
    assert f"proved Obligations.total for {item}" in result.stderr
    assert "sorryAx" not in result.stderr
    return result.stdout


def check_scan(bits, options):
    result = subprocess.run(
        [ALUNAN, "prove-lean", "--item", "scan", *options, SOURCE],
        capture_output=True, text=True, check=False,
    )
    assert result.returncode == 2, result.stderr
    assert "theorem total" in result.stdout and "sorry" not in result.stdout
    for expected in [
        "open obligation for scan", "unsolved goals", f"x0 < 2 ^ {bits}",
        "Value.cell x0", "∃ fuel", "fn scan(src: &mut Counter)",
    ]:
        assert expected in result.stderr, result.stderr
    source = SOURCE.read_bytes()
    call = b"src.next()"
    for start in [source.index(call), source.rindex(call)]:
        assert any(
            line.startswith("-- inst 0 ") and line.endswith(f" {start} {start + len(call)}")
            for line in result.stderr.splitlines()
        ), result.stderr


with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    shutil.copyfile(ROOT / "verification/Alunan.lean", work / "Alunan.lean")
    lean("-o", "Alunan.olean", "Alunan.lean")
    graphs = {
        bits: subprocess.check_output(
            [ALUNAN, "dump-lean", "--item", "Counter.next", *options, SOURCE], text=True,
        )
        for bits, options in TARGETS.items()
    }
    for bits, options in TARGETS.items():
        total = prove("Counter.next", SOURCE, options)
        graph = graphs[bits]
        subject(graph)
        proof = work / "Obligations.lean"
        proof.write_text(total + f"""
example : ∀ n : Nat, n < 2^{bits} → ∃ fuel,
    (match program.run fuel [.cell n] with
    | some (.returned v []) => v.valid {bits} program.root.result
    | _ => false) = true := Obligations.total

private def name (s : String) := s.toUTF8.data.toList.map UInt8.toNat
example : program.run 32 [.cell 2] =
    some (.returned (.ok (.optionalByte (some 255))) []) := by decide +kernel
example : program.run 32 [.cell (2^{bits} - 1)] =
    some (.returned (.error (.variant (name "Fault") [name "Broken"] 0)) []) := by decide +kernel
example : program.run 32 [.cell (2^{bits})] = none := by decide +kernel
""")
        lean(proof.name)
        proof.write_text(total)
        assert graph.count(".branch 3 1 2") == 1
        subject(graph.replace(".branch 3 1 2", ".branch 3 2 1"))
        failure = lean(proof.name, status=1)
        assert "x0 = 0" in failure and "false = true" in failure, failure
        subject(graphs[32 if bits == 64 else 64])
        failure = lean(proof.name, status=1)
        assert f"program.bits = {bits}" in failure, failure
        check_scan(bits, options)
        print(f"Checked {bits}-bit next, unsafe subtraction, width mismatch and open scan")

    step = work / "Step.alu"
    step.write_text("""struct Gauge { remaining: usize }
fn step(fallback: usize, gauge: &mut Gauge) -> usize {
    if gauge.remaining == 0 { return fallback; }
    gauge.remaining -= 1;
    gauge.remaining
}
""")
    prove("step", step)
