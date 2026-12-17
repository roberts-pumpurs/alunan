"""Check totality and receiver progress for every valid initial count."""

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


def full_range(bits):
    return f"""
example : ∀ n : Nat, n < 2^{bits} → ∃ fuel,
    (match program.run fuel [.cell n] with
    | some (.returned v []) => v.valid {bits} program.root.result
    | _ => false) = true := Obligations.total
"""


def check_open_scan(bits, options, source):
    scan = work / "Open.alu"
    scan.write_text(source)
    result = subprocess.run(
        [ALUNAN, "prove-lean", "--item", "scan", *options, scan],
        capture_output=True, text=True, check=False,
    )
    assert result.returncode == 2, result.stderr
    assert "theorem total" in result.stdout and "sorry" not in result.stdout
    for expected in [
        "open obligation for scan", "unsolved goals", f"x0 < 2 ^ {bits}",
        "Value.cell x0", "∃ fuel", "fn scan(src: &mut Counter)",
    ]:
        assert expected in result.stderr, result.stderr
    source = scan.read_bytes()
    call = b"src.next()"
    for start in [source.index(call), source.rindex(call)]:
        assert any(
            line.startswith("-- inst 0 ") and line.endswith(f" {start} {start + len(call)}")
            for line in result.stderr.splitlines()
        ), result.stderr


def check_scan(bits, options, source, mutations):
    total = prove("scan", source, options)
    graph = subprocess.check_output(
        [ALUNAN, "dump-lean", "--item", "scan", *options, source], text=True,
    )
    subject(graph)
    proof = work / "Obligations.lean"
    proof.write_text(total + full_range(bits))
    lean(proof.name)
    proof.write_text(total)
    for old, new, expected in mutations:
        assert graph.count(old) == 1
        subject(graph.replace(old, new))
        failure = lean(proof.name, status=1)
        assert expected in failure and "timeout" not in failure, failure


def check_scans(bits, options):
    check_scan(bits, options, SOURCE, [
        # Store the old count. The first call can still return a valid result.
        (".storeField 0 12", ".storeField 0 11", "decreases n.succ n.succ n.succ"),
        # Store one forever, so the loop keeps receiving Some(255).
        (".storeField 0 12", ".storeField 0 10", "decreases n.succ 1 1"),
        # The second move reads a slot the first move cleared.
        ("⟨11, .take 4⟩", "⟨11, .take 4⟩, ⟨11, .take 4⟩", "State.stuck"),
    ])

    longer = work / "Longer.alu"
    longer.write_text(SOURCE.read_text().replace("scan", "consume").replace("Counter", "Stream")
                      .replace("left > 2", "left > 4").replace("left == 1", "left == 3"))
    prove("consume", longer, options)

    seven = work / "Seven.alu"
    seven.write_text(SOURCE.read_text().replace("left > 2", "left > 7").replace("left == 1", "left == 6"))
    check_scan(bits, options, seven, [
        # Exhaustion has no payload.
        (".branch 24 14 15", ".branch 24 15 14", "State.stuck"),
        # Subtract two even when just one byte remains.
        ("⟨10, .constant 1⟩", "⟨10, .constant 2⟩", "2 ≤ n.succ"),
    ])

    billion = work / "Billion.alu"
    guarded = SOURCE.read_text().replace("left > 2", "left > 1000000000")
    billion.write_text(guarded)
    check_scan(bits, options, billion, [
        (".storeField 0 12", ".storeField 0 11", "decreases n.succ n.succ n.succ"),
    ])
    billion.write_text(guarded.replace("left == 1", "left == 999999999"))
    prove("scan", billion, options)

    unbounded = work / "Unbounded.alu"
    guard = "if self.left > 2 { return Err(Fault.Broken); }"
    source = SOURCE.read_text().replace(guard, "")
    unbounded.write_text(source.replace("left == 1", "left != 0"))
    check_scan(bits, options, unbounded, [
        # Restore the pre-subtraction count, even for the first pull.
        (".storeField 0 8", ".storeField 0 7", "decreases n.succ n.succ n.succ"),
        # Reset the receiver to one on every successful pull.
        (".storeField 0 8", ".storeField 0 6", "decreases n.succ 1 1"),
        # Read the payload on exhaustion.
        (".branch 24 14 15", ".branch 24 15 14", "State.stuck"),
    ])

    scan = work / "NotThree.alu"
    for text in [source, guarded]:
        scan.write_text(text.replace("left == 1", "left != 3"))
        prove("scan", scan, options)

    # The last two tests select the same bytes. Neither bounds the scan.
    for test in ["3 != self.left", "self.left > 3", "4 <= self.left"]:
        unbounded.write_text(source.replace("self.left == 1", test))
        prove("scan", unbounded, options)

    asymmetric = work / "Asymmetric.alu"
    asymmetric.write_text(guarded.replace("self.left == 1", "3 <= self.left")
                          .replace("return Ok(Some(255u8));", "let b = 255u8; return Ok(Some(b));"))
    check_scan(bits, options, asymmetric, [
        ("⟨18, .copy 17⟩", "⟨18, .copy 21⟩", "State.stuck"),
        ("⟨22, .someByte 21⟩", "⟨22, .someByte 17⟩", "State.stuck"),
    ])

    nested = "if self.left == 2 { return Ok(Some(42u8)); }\n        if self.left != 3"
    for text in [source, guarded]:
        check_open_scan(bits, options, text.replace("if self.left == 1", nested))
    finite = work / "Finite.alu"
    finite.write_text(SOURCE.read_text().replace("if self.left == 1", nested))
    prove("scan", finite, options)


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
        proof.write_text(total + full_range(bits) + f"""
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
        check_scans(bits, options)
        print(f"Checked {bits}-bit next, finite scans, induction, mutations and open goals")

    step = work / "Step.alu"
    step.write_text("""struct Gauge { remaining: usize }
fn step(fallback: usize, gauge: &mut Gauge) -> usize {
    if gauge.remaining == 0 { return fallback; }
    gauge.remaining -= 1;
    gauge.remaining
}
""")
    prove("step", step)
