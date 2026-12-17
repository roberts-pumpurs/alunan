"""Prove ordinary functions, then break subtraction safety and loop progress."""

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ALUNAN = ROOT / "target/debug/alunan"
SOURCE = ROOT / "tests/programs/obligations.alu"
COMPTIME = SOURCE.with_name("comptime.alu")


def prove(item, *options, source=SOURCE, status=0):
    result = subprocess.run(
        [ALUNAN, "prove-lean", "--item", item, *options, source],
        capture_output=True,
        check=False,
        text=True,
    )
    assert result.returncode == status, result.stderr
    if status == 0:
        assert f"proved Obligations.total for {item}" in result.stderr, result.stderr
        assert "sorryAx" not in result.stderr
    return result


def lean(*args, status=0):
    result = subprocess.run(
        ["lean", *args],
        cwd=work,
        capture_output=True,
        check=False,
        text=True,
        env={**os.environ, "LEAN_PATH": str(work)},
    )
    assert result.returncode == status, result.stdout + result.stderr
    return result.stdout


def check_mutations(item, source, changes, *options):
    (work / "Obligations.lean").write_text(prove(item, *options, source=source).stdout)
    graph = subprocess.check_output(
        [ALUNAN, "dump-lean", "--item", item, *options, source], text=True,
    )
    for before, after, diagnostic in changes:
        assert graph.count(before) == 1, before
        (work / "Subject.lean").write_text(graph.replace(before, after))
        lean("-o", "Subject.olean", "Subject.lean")
        failure = lean("Obligations.lean", status=1)
        assert diagnostic in failure, (before, after, failure)


with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    source = prove("distance").stdout
    graph = subprocess.check_output(
        [ALUNAN, "dump-lean", "--item", "distance", SOURCE],
        text=True,
    )
    shutil.copyfile(ROOT / "verification/Alunan.lean", work / "Alunan.lean")
    lean("-o", "Alunan.olean", "Alunan.lean")
    (work / "Obligations.lean").write_text(source)
    (work / "Subject.lean").write_text(graph.replace(".binary .lt ", ".binary .gt "))
    lean("-o", "Subject.olean", "Subject.lean")
    failure = lean("Obligations.lean", status=1)
    assert "unsolved goals" in failure and "x0" in failure and "x1" in failure, failure
    print(
        "Lean rejected subtraction on the wrong branch and showed the input hypotheses"
    )

    loop = prove("count").stdout
    graph = subprocess.check_output(
        [ALUNAN, "dump-lean", "--item", "count", SOURCE],
        text=True,
    )
    assert graph.count(".constant 1") == 1
    (work / "Subject.lean").write_text(graph.replace(".constant 1", ".constant 0"))
    (work / "Obligations.lean").write_text(loop)
    lean("-o", "Subject.olean", "Subject.lean")
    failure = lean("Obligations.lean", status=1)
    assert "i0 + 1" in failure and "i0.add 0" in failure, failure
    print("Lean rejected the back edge that leaves the counter unchanged")

    search = prove("containsZero").stdout
    graph = subprocess.check_output(
        [ALUNAN, "dump-lean", "--item", "containsZero", SOURCE],
        text=True,
    )
    # The word holding the length has the same type as the byte index.
    assert graph.count(".index 0 6") == 1
    (work / "Subject.lean").write_text(graph.replace(".index 0 6", ".index 0 4"))
    (work / "Obligations.lean").write_text(search)
    lean("-o", "Subject.olean", "Subject.lean")
    failure = lean("Obligations.lean", status=1)
    assert "omega" in failure and "x0" in failure, failure
    print("Lean rejected the read at the end of the slice")

    # Each counter must make progress even if the other still advances.
    for item, counters in [
        ("nested", ("i1", "i0")),
        ("consecutive", ("i0", "i1")),
        ("countThenReach", ("i0", "i0")),
    ]:
        proof = prove(item).stdout
        graph = subprocess.check_output(
            [ALUNAN, "dump-lean", "--item", item, SOURCE],
            text=True,
        )
        before, between, after = graph.split(".constant 1")
        (work / "Obligations.lean").write_text(proof)
        for (first, second), counter in zip([(0, 1), (1, 0)], counters, strict=True):
            (work / "Subject.lean").write_text(
                f"{before}.constant {first}{between}.constant {second}{after}"
            )
            lean("-o", "Subject.olean", "Subject.lean")
            failure = lean("Obligations.lean", status=1)
            assert f"{counter}.add 0" in failure and f"{counter} + 1" in failure, failure
        print(f"Lean rejected both stalled increments in {item}")

    # Both the early hit and the exhausted search return to this negation.
    caller = prove("noZero").stdout
    graph = subprocess.check_output(
        [ALUNAN, "dump-lean", "--item", "noZero", SOURCE],
        text=True,
    )
    assert graph.count(".neg 1") == 1
    (work / "Subject.lean").write_text(graph.replace(".neg 1", ".neg 2"))
    (work / "Obligations.lean").write_text(caller)
    lean("-o", "Subject.olean", "Subject.lean")
    failure = lean("Obligations.lean", status=1)
    assert failure.count("State.stuck") >= 2, failure
    print("Lean rejected an uninitialized caller read on both exits of a search")

    conditional = prove("branchAfterCall").stdout
    graph = subprocess.check_output(
        [ALUNAN, "dump-lean", "--machine", "--item", "branchAfterCall", SOURCE],
        text=True,
    )
    (work / "Subject.lean").write_text(graph)
    shutil.copyfile(ROOT / "verification/BranchChecks.lean", work / "BranchChecks.lean")
    lean("-o", "Subject.olean", "Subject.lean")
    lean("BranchChecks.lean")
    # Swapping the successors preserves totality but changes which helper runs.
    assert graph.count(".branch 3 1 2") == 1
    (work / "Subject.lean").write_text(graph.replace(".branch 3 1 2", ".branch 3 2 1"))
    lean("-o", "Subject.olean", "Subject.lean")
    failure = lean("BranchChecks.lean", status=1)
    assert "calls []" in failure and "calls [0]" in failure, failure
    (work / "Obligations.lean").write_text(conditional)
    failure = lean("Obligations.lean", status=1)
    assert "arm2" in failure, failure
    print("Lean rejected swapped successors between counting helpers")

    for item, changes in [
        ("countDown", [(".constant 1", ".constant 0", "i0.sub 0"),
                       (".binary .gt", ".binary .ge", "omega")]),
        ("reverseSearch", [(".index 0 7", ".index 0 3", "omega")]),
    ]:
        (work / "Obligations.lean").write_text(prove(item).stdout)
        graph = subprocess.check_output(
            [ALUNAN, "dump-lean", "--item", item, SOURCE], text=True,
        )
        for before, after, diagnostic in changes:
            assert graph.count(before) == 1
            (work / "Subject.lean").write_text(graph.replace(before, after))
            lean("-o", "Subject.olean", "Subject.lean")
            failure = lean("Obligations.lean", status=1)
            assert diagnostic in failure and "i0" in failure, failure
    print("Lean rejected a stalled countdown, underflow and a read before the decrement")

    (work / "Obligations.lean").write_text(prove("seek").stdout)
    graph = subprocess.check_output(
        [ALUNAN, "dump-lean", "--item", "seek", SOURCE], text=True,
    )
    before, between, after = graph.split(".constant 1")
    assert graph.count(".binary .add") == graph.count(".binary .sub") == 1
    for mutant in [
        f"{before}.constant 0{between}.constant 1{after}",
        f"{before}.constant 1{between}.constant 0{after}",
        graph.replace(".binary .add", ".binary .sub"),
        graph.replace(".binary .sub", ".binary .add"),
    ]:
        (work / "Subject.lean").write_text(mutant)
        lean("-o", "Subject.olean", "Subject.lean")
        failure = lean("Obligations.lean", status=1)
        assert "omega" in failure and "i0" in failure and "x1" in failure, failure
    print("Lean rejected a stall and a step away from the target in each arm of seek")

    (work / "Obligations.lean").write_text(prove("reducePair").stdout)
    graph = subprocess.check_output(
        [ALUNAN, "dump-lean", "--item", "reducePair", SOURCE], text=True,
    )
    # Each subtraction pays for an increment. Removing the break also
    # permits that increment on the largest word, even as the sum falls.
    for before, after in [
        ("16, .constant 2", "16, .constant 1"),
        ("21, .constant 2", "21, .constant 1"),
        ("16, .constant 2", "16, .constant 3"),
        ("21, .constant 2", "21, .constant 3"),
        (".binary .ge 13 14", ".binary .lt 13 14"),
    ]:
        assert graph.count(before) == 1
        (work / "Subject.lean").write_text(graph.replace(before, after))
        lean("-o", "Subject.olean", "Subject.lean")
        failure = lean("Obligations.lean", status=1)
        assert "omega could not prove" in failure, failure
    print("Lean rejected unchanged sums, underflow in each arm and overflow after a missed break")

    # With columns = 3, (1, 0) becomes (0, 3). The sum increases.
    (work / "Obligations.lean").write_text(prove("resetPair").stdout)
    graph = subprocess.check_output(
        [ALUNAN, "dump-lean", "--item", "resetPair", SOURCE], text=True,
    )
    for before, after in [
        ("13, .constant 1", "13, .constant 0"),  # Stall the column.
        ("14, .constant 1", "14, .constant 2"),  # Underflow at row 1.
        (".binary .sub 2 14", ".copy 0"),  # Reset both words and repeat.
        ("⟨[], .jump 1⟩", "⟨[], .jump 7⟩"),  # Cycle without visiting the header.
    ]:
        assert graph.count(before) == 1
        (work / "Subject.lean").write_text(graph.replace(before, after))
        lean("-o", "Subject.olean", "Subject.lean")
        failure = lean("Obligations.lean", status=1)
        assert "omega could not prove" in failure, failure
    print("Lean rejected a stalled column, row underflow and both cycles")

    check_mutations("matches", COMPTIME, [
        (".binary .gt 2 3", ".binary .lt 2 3", "omega could not prove"),
        (".binary .lt 16 17", ".binary .le 16 17", "omega could not prove"),
        (".index 0 21", ".index 1 21", "omega could not prove"),
        (".index 1 23", ".index 1 17", "omega could not prove"),
        ("29, .constant 1", "29, .constant 0", "i1.add 0"),
        ("31, .constant 1", "31, .constant 0", "i0.add 0"),
        # An empty pattern can reach start == usize::MAX if the hit test fails.
        ("27, .len 1", "27, .constant 1", "omega could not prove"),
    ])
    print("Lean rejected unsafe guards, reads, stalled scans and a missed early return")

    # wasm32 has no launcher for the fixture's main(argv). Keep matches verbatim.
    scan = work / "scan.alu"
    source = COMPTIME.read_text()
    search = source[source.index("fn matches("):]
    scan.write_text(search)
    prove("matches", "--target", "wasm32-wasip2", source=scan)

    renamed = search.replace(
        "fn matches(line: Bytes, pattern: Bytes)", "fn scan(pattern: Bytes, line: Bytes)"
    )
    scan.write_text(renamed)
    prove("scan", source=scan)

    reversed_inner = renamed.replace("i < pattern.len()", "pattern.len() > i")
    scan.write_text(reversed_inner)
    prove("scan", source=scan)
    prove("scan", "--target", "wasm32-wasip2", source=scan)

    reversed_all = (
        reversed_inner.replace("pattern.len() > line.len()", "line.len() < pattern.len()")
        .replace("start <= line.len() - pattern.len()", "line.len() - pattern.len() >= start")
        .replace("line[start + i] == pattern[i]", "pattern[i] == line[start + i]")
        .replace("i == pattern.len()", "pattern.len() == i")
    )
    scan.write_text(reversed_all)
    prove("scan", "--target", "wasm32-wasip2", source=scan)
    check_mutations("scan", scan, [
        (".binary .gt 16 17", ".binary .ge 16 17", "omega could not prove"),
        (".binary .ge 10 11", ".binary .le 10 11", "omega could not prove"),
        (".index 0 19", ".index 0 16", "omega could not prove"),
        ("29, .constant 1", "29, .constant 0", "i1.add 0"),
        ("31, .constant 1", "31, .constant 0", "i0.add 0"),
    ])
    print("Proved reversed comparisons at both widths and rejected unsafe changes")

    guarded = reversed_all.replace(
        "    if line.len()", "    if pattern.len() == 0 { return true; }\n    if line.len()"
    )
    scan.write_text(guarded)
    for options in [(), ("--target", "wasm32-wasip2")]:
        check_mutations("scan", scan, [
            (".ret 5", ".ret 9", "State.stuck"),
            (".binary .lt 6 7", ".binary .gt 6 7", "omega could not prove"),
            (".index 0 23", ".index 0 20", "omega could not prove"),
            ("35, .constant 1", "35, .constant 0", "i0.add 0"),
        ], *options)
        check_mutations("guardedCount", SOURCE, [
            (".binary .gt 0 1", ".binary .lt 0 1", "omega could not prove"),
            (".constant 1", ".constant 0", "i0.add 0"),
        ], *options)
    print("Proved both guarded loops and rejected broken returns, reads and steps at both widths")

    early = guarded.replace(
        "i += 1;", "if pattern.len() == 1 { return true; } i += 1;"
    )
    for bits, options in [(64, ()), (32, ("--target", "wasm32-wasip2"))]:
        scan.write_text(early)
        check_mutations("scan", scan, [
            (".ret 38", ".ret 36", "State.stuck"),
            ("39, .constant 1", "39, .constant 0", "i1.add 0"),
        ], *options)
        check_mutations("matchesPairs", SOURCE, [
            ("51, .constant 1", "51, .constant 0", "i1.add 0"),
            ("52, .constant 2", "52, .constant 0", "i1.add 0"),
            ("52, .constant 2", "52, .constant 3", "omega could not prove"),
            (".binary .lt 35 36", ".binary .le 35 36", "omega could not prove"),
            (".index 0 44", ".index 0 36", "omega could not prove"),
            (".index 1 48", ".index 1 36", "omega could not prove"),
        ], *options)

        # A break takes a third path to the full-match test.
        breaking = early.replace("== 1 { return true;", "== 1 { break;")
        scan.write_text(breaking)
        check_mutations("scan", scan, [
            ("[], .jump 10", "[], .jump 8", "could not unify"),
            (".index 0 23", ".index 0 20", "omega could not prove"),
            ("38, .constant 1", "38, .constant 0", "i1.add 0"),
            ("37, .constant 1", "37, .constant 0", "i0.add 0"),
        ], *options)

        # The second decision sees either the original i or i + 1.
        joined = breaking.replace(
            "{ break; }", "{ i += 1; } if i == pattern.len() { break; }"
        )
        scan.write_text(joined)
        check_mutations("scan", scan, [
            ("38, .constant 1", "38, .constant 2", "omega could not prove"),
            (".index 0 23", ".index 0 20", "omega could not prove"),
            ("42, .constant 1", "42, .constant 0", "j.add 0"),
            ("37, .constant 1", "37, .constant 0", "i0.add 0"),
        ], *options)

        # Each of three joins has two incoming edges and one proof.
        stop = "if i == pattern.len() { break; }"
        chain = joined.replace(stop, "if i < pattern.len() { i += 1; } " * 2 + stop)
        scan.write_text(chain)
        proof = prove("scan", *options, source=scan).stdout
        for block in (15, 17, 19):
            assert proof.count(f"have join{block} ") == 1, proof
            assert proof.count(f"apply join{block} ") == 2, proof

        # A third loop needs its own induction before the break.
        unsupported = joined.replace(stop, "while i < pattern.len() { i += 1; } " + stop)
        scan.write_text(unsupported)
        loop = prove("scan", *options, source=scan, status=2)
        for block, guard in [
            (8, "pattern.len() > i"),
            (11, "pattern.len() == 1"),
            (16, "i < pattern.len()"),
            (18, "i == pattern.len()"),
        ]:
            start = unsupported.index(guard)
            span = f"-- exit 0 {block} {start} {start + len(guard)}"
            assert span in loop.stderr, loop.stderr
        for expected in [
            "open obligation for scan",
            "scan.alu:1:1",
            "unsolved goals",
            f"x0.length < 2 ^ {bits}",
            f"x1.length < 2 ^ {bits}",
            "bytes0 : (x0.all fun x => decide (x < 256)) = true",
            "bytes1 : (x1.all fun x => decide (x < 256)) = true",
            "∃ fuel",
        ]:
            assert expected in loop.stderr, loop.stderr
        assert "theorem total" in loop.stdout and "sorry" not in loop.stdout
    print("Proved breaks, early returns and steps of one or two bytes at both widths")

    # The resettable counter occupies the earlier slot.
    clock = work / "clock.alu"
    clock.write_text("""fn tick(minutes: usize, delay: usize) -> usize {
    if delay != 0 { return delay - 1; }
    let mut seconds = 0;
    let mut left = minutes;
    while left > 0 || seconds > 0 {
        if seconds > 0 { seconds -= 1; }
        else { left -= 1; seconds = 59; }
    }
    left
}
""")
    prove("tick", source=clock)

prove("resetPair", "--target", "wasm32-wasip2")
prove("reducePair", "--target", "wasm32-wasip2")
prove("full", "--target", "wasm32-wasip2")
prove("seek", "--target", "wasm32-wasip2")
prove("countBackAndForth", "--target", "wasm32-wasip2")
prove("chooseSearch", "--target", "wasm32-wasip2")
prove("twoCounts")
prove("bothSearches", "--target", "wasm32-wasip2")
prove("countThroughHelper")
prove("twiceRemoved", "--target", "wasm32-wasip2")
prove("passes", "--target", "wasm32-wasip2")
prove("triangular", "--target", "wasm32-wasip2")
prove("reach", "--target", "wasm32-wasip2")
prove("advance", "--target", "wasm32-wasip2")
prove("first")
prove("parity")
print("Proved reducePair, resetPair and matches at both widths.")
