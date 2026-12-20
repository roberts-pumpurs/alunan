"""Run from the repository root with Lean 4.36.0 and a debug alunan build."""

import os
import socket
import subprocess
import tempfile
from contextlib import ExitStack
from pathlib import Path

from stream_replay import connect

ROOT = Path(__file__).resolve().parents[1]
ALUNAN = Path(os.environ.get("ALUNAN", ROOT / "target/debug/alunan")).resolve()
LIB = ROOT / "verification"


def execute(*command, cwd=ROOT, status=0, env=None):
    proc = subprocess.run(command, cwd=cwd, env=env, text=True, capture_output=True, check=False)
    if proc.returncode != status:
        raise RuntimeError(f"{command} returned {proc.returncode}, expected {status}\n"
                           f"{proc.stdout}{proc.stderr}")
    return proc.stdout


def export(item, *args, cwd=ROOT):
    return execute(ALUNAN, "dump-lean", "--item", item, *args, cwd=cwd)


def identity(data, key):
    prefix = f"-- {key} "
    value, = (line.removeprefix(prefix) for line in data.splitlines() if line.startswith(prefix))
    return value


def prove(data, cases, work):
    file = work / "Subject.lean"
    file.write_text(data + "".join(
        f"example : Subject.program.run 256 [{args}] = some (.returned ({value}) []) "
        ":= by decide +kernel\n" for args, value in cases))
    execute("lean", file, cwd=work)


def must_fail(data, work):
    file = work / "Mutation.lean"
    file.write_text(data)
    if "is false" not in execute("lean", file, cwd=work, status=1):
        raise AssertionError("expected Lean to disprove the mutated claim")


def exercise(source, item, cases, work, subject=None):
    file = work / "probe.alu"
    binary = work / "probe"
    # Report the first wrong result through the same command in both engines.
    checks = "".join(f"    if {item}({args}) != {want} {{ return {i}; }}\n"
                     for i, (args, want, _, _) in enumerate(cases, 1))
    file.write_text(source + "\nfn main() -> Int {\n" + checks + "    0\n}\n")
    execute(ALUNAN, "run", file)
    execute(ALUNAN, "build", file, "-o", binary)
    execute(binary)
    data = export(item, file)
    if subject:
        if identity(subject, "graph") != identity(data, "graph"):
            raise AssertionError(f"{item} changed when compiled in isolation")
        data = subject
    prove(data, [(args, want) for _, _, args, want in cases], work)
    return data


def compare_driver(file, work, status=0, args=()):
    execute(ALUNAN, "run", file, "--", *args, status=status)
    binary = work / "driver"
    execute(ALUNAN, "build", file, "-o", binary)
    execute(binary, *args, status=status)


def compile_graph(data, module, work):
    (work / f"{module}.lean").write_text(data)
    execute("lean", "-o", f"{module}.olean", f"{module}.lean", cwd=work)


def audit(work, module, *names, requirement="", lib=LIB):
    execute("lean", "-o", work / f"{module}.olean", f"{module}.lean", cwd=lib)
    checker = work / "CheckProof.lean"
    checks = "".join(f"#audit_proof {name}\n" for name in names)
    checker.write_text(f"import Audit\nimport {module}\n{requirement}\n{checks}")
    print(execute("lean", checker.name, cwd=work).strip())


def reject_untrusted_helpers(work):
    proof = work / "Incomplete.lean"
    for helper, forbidden in [("theorem helper : False := by sorry", "sorryAx"),
                              ("axiom helper : False", "helper")]:
        proof.write_text(f"{helper}\ntheorem claim : False := helper\n")
        execute("lean", "-o", "Incomplete.olean", proof.name, cwd=work)
        checker = work / "CheckProof.lean"
        checker.write_text("import Audit\nimport Incomplete\n#audit_proof claim\n")
        if f"forbidden axiom {forbidden}" not in execute("lean", checker.name, cwd=work, status=1):
            raise AssertionError(f"expected rejection of {forbidden}")


def storage(work):
    file = LIB / "array.alu"
    graph = exercise(file.read_text(), "savedByte", [
        (f"{i}, 91u8", f"{want}u8", f".scalar .usize {i}, .scalar .u8 91", f".scalar .u8 {want}")
        for i, want in enumerate([7, 91, 7, 7])
    ], work)
    machine = export("savedByte", "--machine", file)
    assert identity(machine, "graph") == identity(graph, "graph")
    compile_graph(machine, "MachineRoot", work)
    audit(work, "ArrayChecks", "ArrayChecks.changes", "ArrayChecks.independent",
          "Subject.machine_agrees")

    # A store at the length, a reversed range and an oversized end must
    # get stuck. List.set, drop and take alone would silently accept them.
    for original, wrong in [(".storeByte 2 0 1", ".storeByte 2 3 1"),
                            (".slice 6 10 11", ".slice 6 11 10"),
                            ("⟨11, .constant 3⟩", "⟨11, .constant 4⟩")]:
        assert graph.count(original) == 1
        check = work / "Stuck.lean"
        check.write_text(graph.replace(original, wrong) +
                         "example : Subject.program.run 64 [.scalar .usize 1, .scalar .u8 91] "
                         "= some (.stuck []) := by decide +kernel\n")
        execute("lean", check, cwd=work)
    must_fail(graph.replace(".storeByte 2 0 1", ".storeByte 12 0 1"), work)

    file = LIB / "loans.alu"
    graph = exercise(file.read_text(), "observe", [
        (f"{x}u8", f"{x}u8", f".scalar .u8 {x}", f".scalar .u8 {x}")
        for x in [0, 91, 255]
    ], work)
    machine = export("observe", "--machine", file)
    assert identity(machine, "graph") == identity(graph, "graph")
    compile_graph(machine, "MachineRoot", work)
    audit(work, "LoanChecks", "LoanChecks.exclusive", "LoanChecks.restored")
    # Both arguments have array type. They must name distinct owners.
    must_fail(graph.replace(".call (.body 2) [1, 0, 2]", ".call (.body 2) [1, 1, 2]"), work)
    exercise(file.read_text(), "afterError", [
        (str(i), f"{want}u8", f".scalar .usize {i}", f".scalar .u8 {want}")
        for i, want in enumerate([81, 7, 81])
    ], work)
    exercise(file.read_text(), "partialError", [
        (str(i), "81u8", f".scalar .usize {i}", ".scalar .u8 81")
        for i in [1, 2]
    ], work)

    audit(work, "RangeChecks", "restoreRange_contents")
    source = (LIB / "ranges.alu").read_text()
    for item, expected in [("adjacent", [7, 17, 7, 91, 7, 7]),
                           ("nestedRange", [7, 17, 33, 91, 7, 7])]:
        graph = exercise(source, item, [
            (str(i), f"{x}u8", f".scalar .usize {i}", f".scalar .u8 {x}")
            for i, x in enumerate(expected)
        ], work)
        if item == "adjacent":
            # Distinct slots can still refer to overlapping bytes.
            assert graph.count(".slice 1 5 6") == 1
            invalid = graph.replace(".slice 1 5 6", ".slice 1 2 6")
            check = work / "Overlap.lean"
            check.write_text(invalid +
                             "example : Subject.program.run 64 [.scalar .usize 0] "
                             "= some (.stuck []) := by decide +kernel\n")
            execute("lean", check, cwd=work)
    exercise(source, "emptyRange", [("", "7u8", "", ".scalar .u8 7")], work)

    # Export the actual server item. Compare with the isolated driver before
    # checking both executables and Lean on empty and nonempty header values.
    server = ROOT / "examples/websocket"
    original = export("handshake.alu::trim", "--bin", "server", "--locked", cwd=server)
    source = (server / "src/handshake.alu").read_text()
    start = source.index("fn trim(")
    function = source[start:source.index("\n}", start) + 2]
    cases = [("", ""), ("  ", ""), (" a ", "a"), ("a b", "a b"), ("\tx\t", "x")]
    driver = work / "trim.alu"
    checks = "".join(f'    if !equal(trim(b"{data}"), b"{want}") {{ return {i}; }}\n'
                     for i, (data, want) in enumerate(cases, 1))
    driver.write_text("use core::bytes::equal;\n" + function + "\nfn main() -> Int {\n" +
                      checks.replace("\t", "\\t") + "    0\n}\n")
    compare_driver(driver, work)
    assert identity(export("trim", driver), "graph") == identity(original, "graph")
    prove(original, [(f".bytes {list(s.encode())}", f".bytes {list(w.encode())}")
                     for s, w in cases], work)


def cursor(work):
    fixture = ROOT / "tests/programs/fallible-finite-cursor.alu"
    graph = export("scan", "--machine", fixture)
    source = fixture.read_text().split("fn main()", 1)[0]
    checks = (LIB / "cursor.alu.in").read_text()
    driver = work / "cursor.alu"
    driver.write_text(source + checks)
    assert identity(export("scan", driver), "graph") == identity(graph, "graph")
    compare_driver(driver, work)
    prove(export("reads", driver), [(".cell 2", ".ok (.scalar .bool 1)")], work)
    compile_graph(graph, "MachineRoot", work)
    audit(work, "CursorChecks", "CursorChecks.exhausted", "CursorChecks.zero",
          "CursorChecks.accepted", "CursorChecks.failed", "CursorChecks.progress",
          "CursorChecks.consumed", "Subject.machine_agrees")

    # A copy leaves the same bytes and result, but the moved option stays live.
    compile_graph(graph.replace(".take ", ".copy "), "MachineRoot", work)
    failure = execute("lean", "CursorChecks.lean", cwd=LIB, status=1)
    assert "moved" in failure and "is false" in failure and failure.count("error:") == 1, failure

    # Both scans return Broken. Only the mutant consumes a count on failure.
    fault = "return Err(Fault.Broken);"
    assert source.count(fault) == 1
    driver.write_text(source.replace(fault, "self.left -= 1; " + fault)
                      + checks.replace("check(3, 2, 3)", "check(3, 2, 2)"))
    compare_driver(driver, work)
    compile_graph(export("scan", "--machine", driver), "MachineRoot", work)
    failure = execute("lean", "CursorChecks.lean", cwd=LIB, status=1)
    assert "outcome 3" in failure and "is false" in failure and failure.count("error:") == 1, failure
    proof = (LIB / "CursorChecks.lean").read_text()
    compile_graph(proof.replace("(broken, .cell 3)", "(broken, .cell 2)"), "Changed", work)


def arguments(work):
    fixture = ROOT / "tests/programs/guarded-byte.alu"
    cases = []
    for args, status in [((), 2), (("ok", "x"), 0), (("x", "ok"), 1), (("ok", ""), 3)]:
        compare_driver(fixture, work, status, args)
        argv = [list(s.encode()) for s in ("p", *args)]
        cases.append((f".arguments {argv}", f".signed {status}"))
    prove(export("main", "--machine", fixture), cases, work)


def lending_caller(work):
    fixture = ROOT / "tests/programs/lending-cursor.alu"
    compare_driver(fixture, work)
    compare_driver(fixture, work, args=("", "ab"))
    compile_graph(export("main", "--machine", fixture), "MachineRoot", work)
    audit(work, "CallerChecks", "CallerChecks.empty", "CallerChecks.noExtras",
          "CallerChecks.supplied", "Subject.machine_agrees")

    changed = work / "changed.alu"
    changed.write_text(fixture.read_text().replace("&first[1..2]", "&first[0..1]"))
    compare_driver(changed, work, status=6)
    compare_driver(changed, work, status=6, args=("", "ab"))
    compile_graph(export("main", "--machine", changed), "MachineRoot", work)
    failure = execute("lean", "CallerChecks.lean", cwd=LIB, status=1)
    assert failure.count("is false") == failure.count("error:") == 3, failure
    proof = (LIB / "CallerChecks.lean").read_text()
    compile_graph(proof.replace(".signed 0", ".signed 6").replace("[98]", "[97]"), "Changed", work)


def lending_cursor(work):
    fixture = ROOT / "tests/programs/lending-cursor.alu"
    graph = export("scan", "--machine", fixture)
    source, _ = fixture.read_text().split("fn main(")
    checks = (LIB / "lending.alu.in").read_text()
    driver = work / "lending.alu"
    driver.write_text(source + checks)
    assert identity(export("scan", driver), "graph") == identity(graph, "graph")
    compare_driver(driver, work)
    prove(export("Pairs.next", fixture), [
        (".cursor [97, 98, 99] 1", ".optionalBytes (some [98, 99])"),
        (".cursor [97, 98, 99] 3", ".optionalBytes none")], work)
    compile_graph(graph, "MachineRoot", work)
    audit(work, "LendingChecks", "LendingChecks.empty", "LendingChecks.single",
          "LendingChecks.accepted", "LendingChecks.wrongOffset", "LendingChecks.mismatch",
          "Subject.machine_agrees")

    reset = export("nextOrReset", "--machine", fixture)
    assert identity(export("nextOrReset", driver), "graph") == identity(reset, "graph")
    replies = [
        (".cursor [97, 98, 99] 1, .scalar .bool 1", ".optionalBytes (some [98, 99])"),
        (".cursor [97, 98, 99] 1, .scalar .bool 0", ".optionalBytes none"),
        (".cursor [97, 98, 99] 2, .scalar .bool 1", ".optionalBytes none")]
    prove(reset, replies, work)
    compile_graph(export("reset", "--machine", driver), "MachineRoot", work)
    audit(work, "ResetChecks", "ResetChecks.kept", "ResetChecks.discarded",
          "ResetChecks.exhausted", "Subject.machine_agrees")

    # Exhaustion still returns None, but restores the wrong offset to the owner.
    changed = source.replace("None => { pairs.at = 0;", "None => { pairs.at = 1;")
    driver.write_text(changed + checks)
    compare_driver(driver, work, status=8)
    prove(export("nextOrReset", "--machine", driver), replies, work)
    compile_graph(export("reset", "--machine", driver), "MachineRoot", work)
    failure = execute("lean", "ResetChecks.lean", cwd=LIB, status=1)
    assert "outcome 2 true 0" in failure and "is false" in failure and failure.count("error:") == 1, failure
    driver.write_text(changed + checks.replace("reset(2, true, 0)", "reset(2, true, 1)"))
    compare_driver(driver, work)
    proof, exhausted = (LIB / "ResetChecks.lean").read_text().split("theorem exhausted")
    adjusted = exhausted.replace("outcome 2 true 0", "outcome 2 true 1").replace("abc 0", "abc 1")
    compile_graph(proof + "theorem exhausted" + adjusted, "Changed", work)

    # On abd both scans return false at offset 2. Only the second view changes.
    view = "Some(&data[i..i + 2])"
    changed = "if data[i + 1] == b'd' { return Some(&data[0..2]); } " + view
    driver.write_text(source.replace(view, changed) + checks.replace("b'b', b'd'", "b'a', b'b'"))
    compare_driver(driver, work)
    compile_graph(export("scan", "--machine", driver), "MachineRoot", work)
    failure = execute("lean", "LendingChecks.lean", cwd=LIB, status=1)
    assert "outcome abd 2" in failure and "is false" in failure and failure.count("error:") == 1, failure
    proof = (LIB / "LendingChecks.lean").read_text()
    compile_graph(proof.replace("some [98, 100]", "some [97, 98]"), "Changed", work)


def reader(work):
    fixture = ROOT / "tests/programs/fallible-cursor.alu"
    source, _ = fixture.read_text().split("fn main<A>(")
    checks = (LIB / "reader.alu.in").read_text()
    driver = work / "reader.alu"
    driver.write_text(source + checks)
    compare_driver(driver, work)
    compile_graph(export("installed", "--machine", driver), "MachineRoot", work)
    audit(work, "ReaderChecks", "ReaderChecks.latched", "ReaderChecks.zero",
          "ReaderChecks.high", "ReaderChecks.propagatesCancellation", "Subject.machine_agrees")

    definitions = (LIB / "ReaderChecks.lean").read_text().split("theorem latched")[0]

    def changed(mutant, expected, status, claim, corrected):
        driver.write_text(mutant + checks)
        compare_driver(driver, work, status)
        graph = export("installed", "--machine", driver)
        compile_graph(graph, "MachineRoot", work)
        failure = execute("lean", "ReaderChecks.lean", cwd=LIB, status=1)
        assert claim in failure and "is false" in failure and failure.count("error:") == 1, failure

        driver.write_text(mutant + expected)
        compare_driver(driver, work)
        assert identity(graph, "graph") == identity(export("installed", driver), "graph")
        compile_graph(definitions + f"example : {corrected} := by decide +kernel\nend ReaderChecks\n",
                      "Changed", work)

    guard = "if self.ended { return Ok(None); }"
    read = "let n = Input.read(&mut buf)?;"
    assert source.count(guard) == source.count(read) == 1
    # Moving the guard preserves both None replies and the final flag.
    late = source.replace(guard, "").replace(read, read + " " + guard)
    changed(late, checks.replace("check(1, 1, true)", "check(1, 2, true)"), 1, "outcome 1",
            """outcome 1 = some ⟨.ok (.scalar .bool 0), .cell 1, .cell 2, [count 0, count 1],
              [⟨eof, .cell 1, 1⟩, ⟨eof, .cell 1, 2⟩]⟩""")

    changed(source.replace("self.ended = true", "self.ended = false"),
            checks.replace("check(1, 1, true)", "check(1, 2, false)"), 1, "outcome 1",
            """outcome 1 = some ⟨.ok (.scalar .bool 0), .cell 0, .cell 2, [count 0, count 1],
              [⟨eof, .cell 0, 1⟩, ⟨byte 255, .cell 0, 2⟩]⟩""")

    changed(source.replace("return Err(ReadError.Cancelled)", "return Err(ReadError.Reset)"),
            checks.replace("ReadError.Cancelled", "ReadError.Reset"), 4, "outcome 0",
            """outcome 0 = some ⟨.error (.read .Reset), .cell 0, .cell 2, [count 1, .error (.read .Reset)],
              [⟨byte 255, .cell 0, 1⟩, ⟨.error (.read .Reset), .cell 0, 2⟩]⟩""")


def results(work):
    exercise((LIB / "patterns.alu").read_text(), "classify", [
        (f"{n}u8", f"{n}u8", f".scalar .u8 {n}", f".scalar .u8 {n}") for n in range(5)
    ], work)
    file = LIB / "results.alu"
    compare_driver(file, work)
    prove(export("sum", file), [
        (".scalar .u32 4294967294, .scalar .u32 1", ".ok (.scalar .u32 4294967295)"),
        (".scalar .u32 4294967295, .scalar .u32 1", ".error .overflow"),
    ], work)
    prove(export("byte", file), [
        (".bytes [97, 98, 99], .scalar .usize 2", ".ok (.scalar .u8 99)"),
        (".bytes [97, 98, 99], .scalar .usize 3", ".error .bounds"),
    ], work)


def matcher_target(work, data, index):
    # The matcher is the root in one export and the shared helper in the other.
    target = data + f"""
namespace Matcher
abbrev index := {index}
abbrev body := (Subject.program.lookup index).get (by decide +kernel)
end Matcher
"""
    compile_graph(target, "MatcherTarget", work)


def prove_matcher(work, data, index):
    matcher_target(work, data, index)
    audit(work, "Matcher", "Matcher.correct", "Matcher.modelAgreement", requirement=f"""
example : Occurrence.matcher Subject.program {index} := Matcher.correct
example : MatchModel.agreesWith Subject.program {index} := Matcher.modelAgreement
""")


def reject_weak_claim(work):
    file = work / "false.alu"
    file.write_text("fn matches(line: Bytes, pattern: Bytes) -> Bool { false }")
    compile_graph(export("matches", file), "FalseRoot", work)
    audit(work, "ForwardOnly", "forwardOnly", "disagrees")
    checker = work / "RequireBoth.lean"
    checker.write_text("import ForwardOnly\n"
                       "example : Occurrence.matcher Subject.program 0 := forwardOnly\n")
    error = execute("lean", checker.name, cwd=work, status=1)
    if "Type mismatch" not in error or "Occurrence.matcher Subject.program 0" not in error:
        raise AssertionError(error)


def explain_report(graph, source):
    print("Checked IR for installed, with no supplied replies")
    print("  Graph", identity(graph, "graph"))
    print("  Source map", identity(graph, "source map"))
    for caller, handler in [(1, "BrokenPipe"), (2, "Sink")]:
        site = f"inst {caller} 1 0"
        start, end = map(int, identity(graph, site).split())
        if source[start:end] != b"Output.line(line)":
            raise AssertionError(f"unmapped request at {site}")
        location = source[:start].count(b"\n") + 1
        print(f"  {site} in examples/line.alu:{location} calls {handler}.line")
    print("  All valid line and pattern bytes. Each prefix preserves request and reply order.")
    print("  Excludes the stdin loop, terminal delivery and native code generation.")


def prove_installation(work, graph, source):
    prove_matcher(work, graph, 3)
    audit(work, "Installed", "Installation.installedCorrect", "Installation.runCorrect", requirement="""
example : Occurrence.installed Subject.program := Installation.installedCorrect
example : Occurrence.runs Subject.program := Installation.runCorrect
""")
    print("Refinement and transferred request bound")
    audit(work, "Refinement", "Refinement.reportRefines", "Refinement.oneRequest", requirement="""
example : ReportAction.refines Subject.program := Refinement.reportRefines
example : ReportAction.atMostOnce Subject.program := Refinement.oneRequest
""")
    explain_report(graph, source)


def reads(work):
    source = (LIB / "reads.alu").read_text()
    driver = work / "reads.alu"
    checks = """
fn main() -> Int {
    if installed(true) != 81u8 { return 1; }
    if installed(false) != 81u8 { return 2; }
    0
}
"""
    driver.write_text(source + checks)
    compare_driver(driver, work)
    machine = export("installed", "--machine", LIB / "reads.alu")
    graph = export("installed", LIB / "reads.alu")
    assert machine.startswith(graph)
    assert identity(machine, "graph") == identity(export("installed", driver), "graph")
    compile_graph(machine, "MachineRoot", work)
    audit(work, "ReadChecks", "ReadChecks.acceptsCount", "ReadChecks.countFits",
          "ReadChecks.observed", "ReadChecks.restored")

    # Three fits the owner but exceeds the two-byte loan. Corrupt only the returned count.
    count = "⟨13, .constant 1⟩"
    assert graph.count(count) == 1
    overcount = graph.replace(count, "⟨13, .constant 3⟩")
    check = work / "Overcount.lean"
    check.write_text(overcount + """
private def request : Event :=
  .request ⟨1, 2, 3, "Input.read".toUTF8.data.toList.map UInt8.toNat, 2⟩ [.bytes [7, 7]]
example : Subject.program.run 64 [.scalar .bool 0] = some (.stuck [request]) := by decide +kernel
""")
    execute("lean", check, cwd=work)

    # A second store leaves both return values and both event histories intact.
    driver.write_text(source.replace("Ok(1)", "into[1] = 99u8; Ok(1)") + checks)
    compare_driver(driver, work)
    compile_graph(export("installed", "--machine", driver), "MachineRoot", work)
    failure = execute("lean", "ReadChecks.lean", cwd=LIB, status=1)
    assert "parents false" in failure and "is false" in failure and failure.count("error:") == 1, failure


def writes(work):
    caller = LIB / "write.alu"
    library = (ROOT / "src/library/writeAll.alu").read_text()
    driver = caller.read_text()
    script = (LIB / "write-handler.alu.in").read_text()
    checks = (LIB / "WriteChecks.lean").read_text()
    original = export("send", "--machine", caller)
    # The interpreter cannot bind native Stdout.write. Install a checked handler
    # at the same private loop, retaining the library definitions verbatim.
    included = work / "included.alu"
    included.write_text(library + driver[driver.index("fn send"):])
    assert identity(export("send", included), "graph") == identity(original, "graph")
    offer = "data[at..data.len()]"
    assert library.count(offer) == 1
    replay = library.replace(offer, "data[0..data.len() - at]")
    mutant = work / "replay.alu"
    mutant.write_text(replay + driver[driver.index("fn send"):])
    for source, definitions, suffix in [(caller, library, "cd"), (mutant, replay, "ab")]:
        graph = original if source == caller else export("send", "--machine", source)
        compile_graph(graph, "MachineRoot", work)
        if source == caller:
            audit(work, "WriteChecks", "WriteChecks.brokenPipe", "WriteChecks.zero",
                  "WriteChecks.success", "WriteChecks.oversized", "Subject.MachineView.agrees")
        else:
            must_fail(checks, work)
            compile_graph(checks.replace("[99, 100]", "[97, 98]"), "Replay", work)

        # Intercept the syscall below write_prefix so the real count check runs.
        code = execute(ALUNAN, "dump-c", source)
        syscall = "write(fd, src.data, request)"
        assert code.count(syscall) == 1
        c = work / "write.c"
        c.write_text((LIB / "write.c").read_text() + code.replace(syscall, "scripted_" + syscall))
        binary = work / "write"
        execute("cc", "-std=c11", c, "-o", binary)
        for raw, reply, status in [
            (-1, "Err(WriteError.BrokenPipe)", 11),
            (0, "Ok(0)", 13),
            (2, "Ok(2)", 10),
            (3, "Err(WriteError.BindingError)", 12),
        ]:
            trace = execute(binary, status=status, env={**os.environ, "SECOND_WRITE": str(raw)})
            assert trace == f"abcd\n{suffix}\n", trace
            interpreted = work / "script.alu"
            handler = script.replace("SECOND", suffix).replace("REPLY", reply)
            interpreted.write_text("use core::bytes::equal;\n" + definitions + handler +
                                   driver[driver.index("    match move result"):])
            execute(ALUNAN, "run", interpreted, status=status)


def ready_binary(work, code, paired=False):
    probe = "write-pair.c" if paired else "write-ready.c"
    task = "static _Thread_local Task *current_task;"
    hooks = [
        ("static Result write_prefix(",
         ("static ssize_t scripted_write(int, const void *, size_t);\n"
          "static Result write_prefix(")),
        ("write(fd, src.data, request)", "scripted_write(fd, src.data, request)"),
        (task, task + "\n" + (LIB / probe).read_text()),
        ("current_task = NULL;", """current_task = NULL;
      if (!s->done) {
        if (s->wait_fd != output_fd || s->wait != POLLOUT) abort();
        parked(s);
      }"""),
        ("switch_task(&s->task, &reactor.dispatcher, 0);", """switch_task(&s->task, &reactor.dispatcher, 0);
  resumed(s);"""),
    ]
    if paired:
        hooks.extend([
            ("{s->wait_fd, s->wait, 0}", "{poll_output(s), s->wait, 0}"),
            ("static _Thread_local Reactor reactor;", "static _Thread_local Reactor reactor;\nstatic long capacity;"),
            ("intptr_t status = drive(driver);", "capacity = atomic_load(&admission_slots);\n  intptr_t status = drive(driver);"),
            ("reactor.count--;", """reactor.count--;
        if (atomic_load(&admission_slots) != capacity - (long)reactor.count) abort();
        released(s);"""),
        ])
    for anchor, replacement in hooks:
        assert code.count(anchor) == 1, anchor
        code = code.replace(anchor, replacement)
    c = work / "ready.c"
    c.write_text(code)
    binary = work / "ready"
    execute("cc", "-std=c11", c, "-o", binary)
    return binary


def ready_native(binary, outcome, writers=1):
    with socket.socket() as reserve:
        reserve.bind(("127.0.0.1", 0))
        address = reserve.getsockname()
    env = dict(os.environ, ALUNAN_LISTEN=f"127.0.0.1:{address[1]}", OUTCOME=outcome)
    read, write = os.pipe()
    with os.fdopen(read, "rb") as output, os.fdopen(write, "wb") as stdout:
        os.set_blocking(write, False)
        with subprocess.Popen([binary], env=env, stdout=stdout, stderr=subprocess.PIPE) as proc:
            stdout.close()
            try:
                with ExitStack() as stack:
                    peers = [stack.enter_context(connect(proc, address)) for _ in range(writers)]
                    results = [stack.enter_context(peer.makefile("rb")).read().decode() for peer in peers]
                if not outcome.endswith("cancelled"):
                    proc.terminate()
                _, events = proc.communicate(timeout=3)
                assert proc.returncode == 0, events
                assert output.read() == b"", "write bypassed the probe"
                return events.decode(), results
            finally:
                if proc.poll() is None:
                    proc.kill()


def paired_native(binary, outcome):
    events, results = ready_native(binary, outcome, writers=2)
    traces = {"a": [], "b": []}
    switches = []
    for line in events.splitlines():
        task, event = line.split(" ", 1)
        if event != "released":
            traces[task].append(event)
        if event in ("park", "ready", "stop", "released"):
            switches.append((task, event))
    assert switches[:2] == [("a", "park"), ("b", "park")], events
    wakes, releases = switches[2::2], switches[3::2]
    assert releases == [(task, "released") for task, _ in wakes], events
    if outcome == "cancelled":
        assert sorted(wakes) == [("a", "stop"), ("b", "stop")], events
    elif outcome.endswith("-cancelled"):
        first = outcome[0]
        other = "b" if first == "a" else "a"
        assert wakes == [(first, "ready"), (other, "stop")], events
    else:
        assert wakes == [(task, "ready") for task in outcome], events
    return [" ".join(traces[task] + [result]) for task, result in zip("ab", results, strict=True)]


def paired_writes(work, code):
    probe = work / "PairTrace.lean"
    cases = {
        "ab": ".ready .ready",
        "ba": ".ready .ready",
        "cancelled": ".cancelled .cancelled",
        "a-ready-b-cancelled": ".ready .cancelled",
        "b-ready-a-cancelled": ".cancelled .ready",
    }
    probe.write_text("import ReadyChecks\n" + "".join(
        f"#eval IO.println (ReadyChecks.pairTrace {wakes})\n" for wakes in cases.values()))
    lines = execute("lean", probe.name, cwd=work).splitlines()
    assert len(lines) == 2 * len(cases), lines
    traces = {case: lines[2*i:2*i+2] for i, case in enumerate(cases)}
    native = ready_binary(work, code, paired=True)
    for outcome, expected in traces.items():
        observed = paired_native(native, outcome)
        assert observed == expected, (outcome, observed, expected)

    # Move the retry back one byte without changing its length or either result.
    retry = """if (!socket_ready(fd, POLLOUT, 0))
      return (Result){.error = WRITE_ERROR, .value = errno};"""
    assert code.count(retry) == 1
    wrong = code.replace(retry, retry + "\n    src.data--;")
    observed = paired_native(ready_binary(work, wrong, paired=True), "ba")
    a, b = traces["ba"]
    assert observed != [a, b] and observed == [
        a.replace("ready cdef 4 ok", "ready bcde 4 ok"),
        b.replace("ready def 3 ok", "ready cde 3 ok")], observed

    # Retry the cancelled suffix but still report the original error to the peer.
    extra = code.replace(retry, """if (!socket_ready(fd, POLLOUT, 0)) {
      int error = errno;
      scripted_write(fd, src.data, src.len);
      return (Result){.error = WRITE_ERROR, .value = error};
    }""")
    native = ready_binary(work, extra, paired=True)
    for outcome, suffix in [("a-ready-b-cancelled", "def 3"), ("b-ready-a-cancelled", "cdef 4")]:
        observed = paired_native(native, outcome)
        expected = traces[outcome]
        assert observed != expected and observed == [
            trace.replace("stop cancelled", f"stop {suffix} cancelled") for trace in expected], observed


def ready_writes(work):
    caller = LIB / "write-ready.alu"
    graph = export("send", "--machine", caller)
    compile_graph(graph, "MachineRoot", work)
    audit(work, "ReadyChecks", "ReadyChecks.success", "ReadyChecks.broken",
          "ReadyChecks.cancelled", "ReadyChecks.requiresWake", "ReadyChecks.bothReady",
          "ReadyChecks.bothCancelled", "ReadyChecks.onlyAReady", "ReadyChecks.onlyBReady",
          "Subject.MachineView.agrees")
    outcomes = ["success", "broken", "cancelled"]
    probe = work / "ReadyTrace.lean"
    probe.write_text("import ReadyChecks\n" + "".join(
        f"#eval IO.println (ReadyChecks.trace .{case})\n" for case in outcomes))
    traces = execute("lean", probe.name, cwd=work).splitlines()
    code = execute(ALUNAN, "dump-c", caller)
    native = ready_binary(work, code)
    for outcome, expected in zip(outcomes, traces, strict=True):
        events, (result,) = ready_native(native, outcome)
        observed = events + result
        assert observed == expected, (observed, expected)

    # Busy retry gives the same offers and result. Only the scheduler trace differs.
    wait = "if (!socket_ready(fd, POLLOUT, 0))"
    assert code.count(wait) == 1
    spinning = ready_binary(work, code.replace(wait, "if (0)"))
    events, (result,) = ready_native(spinning, "success")
    observed = events + result
    assert observed != traces[0] and observed == traces[0].replace("park ready ", ""), observed

    paired_writes(work, code)

    driver = caller.read_text()
    library = (ROOT / "src/library/writeAll.alu").read_text()
    included = driver[driver.index("use std::net"):].replace("fn send(", library + "fn send(")
    mutant = work / "changed.alu"
    mutant.write_text(included)
    assert identity(export("send", mutant), "graph") == identity(graph, "graph")
    checks = (LIB / "ReadyChecks.lean").read_text()
    for original, change in [
        ("data[at..data.len()]", "data[0..data.len() - at]"),
        ("Uncertain(at,", "Uncertain(0,"),
        ("Stdout.writeWhenReady(data)", "Stdout.write(data)"),
    ]:
        assert included.count(original) == 1
        mutant.write_text(included.replace(original, change))
        compile_graph(export("send", "--machine", mutant), "MachineRoot", work)
        must_fail(checks, work)


def trace_binary(work, source, name):
    # The release callback gets only a pointer. Capture the initialized length
    # at both call sites before the runtime clears or replaces the block.
    code = execute(ALUNAN, "dump-c", source)
    release = "a->release(a->context, b->data)"
    assert code.count(release) == 2
    code = code.replace(release, f"(released_len = b->len, {release})")
    c = work / f"{name}.c"
    c.write_text("#define main run_program\n#include <stddef.h>\nstatic size_t released_len;\n"
                 + code + "\n" + (LIB / f"{name}.c").read_text())
    binary = work / name
    execute("cc", "-std=c11", "-I", LIB, c, "-o", binary)
    return binary


def scan(work):
    fixture = ROOT / "tests/programs/fallible-cursor.alu"
    source, _ = fixture.read_text().split("fn main<A>(")
    driver = work / "scan.alu"
    checks = (LIB / "ScanChecks.lean").read_text()
    # Mode, refused allocation request (zero for none), broken pipe.
    cases = {"cancellation": "0 0 0", "exhaustion": "1 0 0", "bodyFailure": "2 0 0",
             "outerRefused": "0 1 0", "innerRefused": "2 2 0", "brokenPipe": "1 0 1"}

    def compare(code, names):
        driver.write_text(code + (LIB / "scan.alu.in").read_text())
        compile_graph(export("installed", "--machine", driver), "MachineRoot", work)
        compile_graph(checks.split("theorem cancelled")[0] + "end ScanChecks\n", "ScanSpec", work)
        probe = work / "Trace.lean"
        probe.write_text("import ScanSpec\nopen ScanChecks\n" + "".join(
            f'#eval IO.println ("trace {name}" ++ trace {name})\n' for name in names))
        observed = execute("lean", probe, cwd=work).splitlines()
        binary = trace_binary(work, driver, "scan")
        args = [f"{name} {cases[name]}" for name in names]
        native = [execute(binary, *case.split()).strip() for case in args]
        assert observed == native, (observed, native)
        output = execute("cargo", "test", "--locked", "--bin", "alunan",
                         "adr_0102_lean::stream::scan_trace", "--", "--ignored", "--nocapture",
                         env={**os.environ, "ALUNAN_TEST_SCAN": str(driver),
                              "ALUNAN_TEST_CASES": "\n".join(args)})
        interpreted = [line for line in output.splitlines() if line.startswith("trace ")]
        assert observed == interpreted, (observed, interpreted)
        return observed

    original = dict(zip(cases, compare(source, cases), strict=True))
    # The wasm32 target accepts the installed handler but has no argv launcher.
    for bits, target in [(64, []), (32, ["--target", "wasm32-wasip2"])]:
        if target:
            installed, _ = driver.read_text().split("fn main<A>(")
            driver.write_text(installed)
            compile_graph(export("installed", "--machine", *target, driver), "MachineRoot", work)
        audit(work, "ScanChecks", "ScanChecks.cancelled", "ScanChecks.exhausted", "ScanChecks.failed",
              "ScanChecks.ignoredAllocation", "ScanChecks.failedAllocation", "ScanChecks.failedOutput",
              "Subject.MachineView.agrees", requirement=f"example : Subject.program.bits = {bits} := rfl")

    free = "Buffer.free(move outer, alloc);"
    early = source.replace("defer " + free, "").replace("return 7;", free + " return 7;")
    early = early.replace("match move result {", free + " match move result {")
    write = f"write {list(b'cancelled')}"
    release = "free 1 [111, 111]"
    for mutant, name, before, after in [
        (early, "cancellation", f"{write} {release}", f"{release} {write}"),
        (source.replace('b"body"', 'b"BODY"'), "bodyFailure", f"write {list(b'body')}",
         f"write {list(b'BODY')}"),
    ]:
        changed, = compare(mutant, [name])
        assert before in original[name] and changed == original[name].replace(before, after), changed
        must_fail("import ScanSpec\nopen ScanChecks\n"
                  f"example : checks {name} = true := by decide +kernel\n", work)


def stream_traces(work, source, cases):
    compile_graph(export("run", "--machine", source), "MachineRoot", work)
    compile_graph((LIB / "StreamSpec.lean").read_text(), "StreamSpec", work)
    probe = work / "Trace.lean"
    probe.write_text("import StreamSpec\nopen StreamChecks\n" + "".join(
        f'#eval IO.println ("trace {case}" ++ trace ({case}))\n' for case in cases))
    observed = execute("lean", probe, cwd=work).splitlines()

    binary = trace_binary(work, source, "stream")
    native = [execute(binary, case).strip() for case in cases]
    assert observed == native, (observed, native)

    output = execute("cargo", "test", "--locked", "--bin", "alunan",
                     "adr_0102_lean::stream::interpreter_trace", "--", "--ignored", "--nocapture",
                     env={**os.environ, "ALUNAN_TEST_STREAM": str(source)})
    interpreted = [line for line in output.splitlines() if line.startswith("trace ")]
    for line in observed:
        assert line in interpreted, (line, interpreted)
    return observed


def stream(work):
    file = ROOT / "examples/stream.alu"
    cases = [f"success {i}" for i in range(1, 6)] + [
        "refusal 1", "refusal 2", "cancelled", "brokenPipe"]
    traces = stream_traces(work, file, cases)
    audit(work, "StreamChecks", "StreamChecks.allSplits", "StreamChecks.firstFailure",
          "StreamChecks.replacementFailure", "StreamChecks.readFailure",
          "StreamChecks.writeFailure", "Subject.MachineView.agrees")

    # Require the exact counterexample in all three engines before checking
    # that Lean rejects the original claim on the regenerated graph.
    source = file.read_text()
    mutant = work / "stream.alu"
    append = "appendGrowing(&mut pending, &chunk[start..i], alloc)"
    read = "let n = Input.read(&mut chunk)?;"
    for old, new, case, result, before, after in [
        ("pending.clear();", "", "success 2", "hit",
         "write [97] free 2 [97]", "write [97, 98, 99, 97] free 2 [97, 98, 99, 97]"),
        (append + "?;", "match " + append + """ {
                        Ok(_) => {},
                        Err(_) => { pending.clear(); return Err(OutOfMemory); },
                    };""", "refusal 2", ".error .memory", "free 1 [97, 98]", "free 1 []"),
        (read, "pending.clear(); " + read, "cancelled", ".error (.read .Cancelled)",
         "free 1 [97]", "free 1 []"),
        ("Output.line(line)?;", "discard Output.line(line);", "brokenPipe",
         ".error (.write .BrokenPipe)", "Some(Err(Write(BrokenPipe)))", "Some(Ok(true))"),
    ]:
        assert source.count(old) == 1
        mutant.write_text(source.replace(old, new))
        changed, = stream_traces(work, mutant, [case])
        original = traces[cases.index(case)]
        assert before in original and changed == original.replace(before, after), changed
        check = work / "Mutation.lean"
        check.write_text("import StreamSpec\nopen StreamChecks\n"
                         f"example : observe ({case}) ≠ some ({result}, {case}) := by decide +kernel\n")
        execute("lean", check, cwd=work)


def split_lines(work):
    file = LIB / "split.alu"
    compare_driver(file, work)
    machine = export("installed", "--machine", file)
    graph = export("installed", file)
    assert machine.startswith(graph)
    compile_graph(machine, "MachineRoot", work)
    compile_graph((LIB / "SplitSpec.lean").read_text(), "SplitSpec", work)
    audit(work, "SplitChecks", "SplitChecks.allSplits", "SplitChecks.cancelledWrite")

    # The first three slots are captures. A six-byte reply exceeds the
    # five-byte destination in the fourth slot and must never reach scan.
    count = "⟨43, .copy 12⟩"
    assert graph.count(count) == 1
    overcount = graph.replace(count, "⟨43, .constant 6⟩")
    mutation = work / "Mutation.lean"
    mutation.write_text("import SplitSpec\n" + overcount + """
example : Subject.program.run 640 [.scalar .usize 2, .scalar .bool 0] =
    some (.stuck ((SplitSpec.expected 2 false).history.take 1)) := by decide +kernel
""")
    execute("lean", mutation, cwd=work)

    # Break the checked source and run the same split through both executables
    # and the regenerated graph. A duplicate request can leave the result intact.
    source = file.read_text().split("fn main()", 1)[0]
    driver = work / "split.alu"
    for old, new, code in [
        ("pending[used] = chunk[i]", "pending[used] = chunk[0]", 5),
        ("if used > 0", "if used > 5", 6),
        ("if cursor == split { return", "if cursor == split { cursor -= 1; return", 4),
        ("return Ok(0u8);", "discard Output.line(&pending[0..used]); return Ok(0u8);", 0),
    ]:
        assert source.count(old) == 1
        driver.write_text(source.replace(old, new) + f"""
fn main() -> Int {{
    if installed(2, false) != {code}u8 {{ return 1; }}
    0
}}
""")
        compare_driver(driver, work)
        graph = export("installed", driver)
        mutation.write_text("import SplitSpec\n" + graph + f"""
example :
    (match Subject.program.run 640 [.scalar .usize 2, .scalar .bool 0] with
    | some (.returned (.scalar .u8 {code}) trace) =>
        decide (trace ≠ (SplitSpec.expected 2 false).history)
    | _ => false) = true := by decide +kernel
""")
        execute("lean", mutation, cwd=work)


def check_observations(work, driver, source):
    compile_graph(export("installed", "--machine", driver), "MachineRoot", work)
    audit(work, "Selectors", "Subject.MachineView.indexed", "Subject.MachineView.located",
          "Selectors.coverage")
    # These three drivers keep all six exit results, including the two hits under Sink.
    duplicate = source.replace("Output.line(line)?;", "Output.line(line)?; Output.line(line)?;")
    masked = source.replace("{ Ok(()) }", "{ Err(WriteError.BrokenPipe) }").replace(
        "handle report(line, pattern) with Sink",
        "let result = handle report(line, pattern) with Sink;\n"
        "    match move result { Ok(hit) => Ok(hit), Err(_) => Ok(true), }")
    for module, text in [("Duplicate", duplicate), ("Masked", masked)]:
        driver.write_text(text)
        compare_driver(driver, work)
        graph = export("installed", driver)
        print(f"{module} counterexample on native graph", identity(graph, "graph"))
        if module == "Duplicate":
            machine = export("installed", "--machine", driver)
            assert machine.startswith(graph)
            compile_graph(machine, "MachineRoot", work)
            audit(work, "MachineChecks", "Subject.machine_agrees", "Subject.MachineView.recorded",
                  "Subject.MachineView.corresponds", "Subject.MachineView.history",
                  "MachineChecks.ambiguous", "MachineChecks.duplicate", "MachineChecks.requestOrigins", "MachineChecks.suspended")
        compile_graph(graph, module + "Root", work)
        audit(work, module, f"{module}.sameAnswer", f"{module}.violates", requirement=f"""
example : ¬ ReportAction.refines Subject.program := {module}.violates
""")

    driver.write_text(source.replace("{ Ok(()) }",
        "{ let mut counter = 0; counter += 1; discard counter; Ok(()) }"))
    compare_driver(driver, work)
    silent = export("installed", driver)
    print("Installed handlers with an extra silent counter update")
    prove_installation(work, silent, driver.read_bytes())
    probe = work / "Counter.lean"
    probe.write_text("""import MatcherTarget
example : (Subject.program.helpers[4].blocks.any fun b => b.code.any fun i =>
    match i.op with | .binary .add .. => true | _ => false) = true := by decide +kernel
""")
    execute("lean", probe.name, cwd=work)


def report(work):
    file = ROOT / "examples/line.alu"
    assumptions = ("--assume", "matches", "--assume", "Output.line")
    original = export("report", file, *assumptions)
    compile_graph(original, "Subject", work)
    audit(work, "Report", "reportContract",
          requirement="example : Report.contract Subject.program := reportContract")

    # Preserve the declarations and replace only the command with test installations.
    driver = work / "line.alu"
    definitions = file.read_text().split("fn main<", 1)[0]
    source = definitions + (LIB / "handlers.alu.in").read_text()
    driver.write_text(source)
    compare_driver(driver, work)
    print("Standalone matcher")
    prove_matcher(work, export("matches", file), 0)
    for target in [(), ("--target", "wasm32-wasip2")]:
        print("Installed handlers", target[-1] if target else "native")
        prove_installation(work, export("installed", driver, *target), driver.read_bytes())
    checker = work / "ModelOnly.lean"
    checker.write_text("import Refinement\n"
                       "example : ReportAction.atMostOnce Subject.program := ReportAction.singleRequest\n")
    failure = execute("lean", checker.name, cwd=work, status=1)
    if "Type mismatch" not in failure or "ReportAction.atMostOnce Subject.program" not in failure:
        raise AssertionError(failure)
    check_observations(work, driver, source)
    driver.write_text(source)
    reject_weak_claim(work)

    # Strict inequality loses the final candidate even for a one-byte exact match.
    exact = ("example : Subject.program.run 128 [.bytes [97], .bytes [97]] = "
             "some (.returned (.scalar .bool 1) []) := by decide +kernel\n")
    (work / "Exact.lean").write_text(export("matches", driver) + exact)
    execute("lean", "Exact.lean", cwd=work)
    driver.write_text(source.replace("while start <=", "while start <"))
    compare_driver(driver, work, status=6)
    strict = export("matches", driver)
    must_fail(strict + exact, work)
    matcher_target(work, strict, 0)
    error = execute("lean", "Matcher.lean", cwd=LIB, status=1)
    if "error:" not in error or "rewrite" not in error:
        raise AssertionError(error[:500])

    # The mutant type-checks and still requests the write, but loses BrokenPipe.
    driver.write_text(source.replace("Output.line(line)?;", "discard Output.line(line);"))
    compare_driver(driver, work, status=1)
    compile_graph(export("report", driver, *assumptions), "Subject", work)
    error = execute("lean", "Report.lean", cwd=LIB, status=1)
    if "Tactic `rfl` failed" not in error:
        raise AssertionError(error)


def main(work):
    os.environ["LEAN_PATH"] = str(work)
    if "version 4.36.0," not in execute("lean", "--version"):
        raise RuntimeError("select leanprover/lean4:v4.36.0")
    for module in ("Alunan", "Audit", "HostTrace", "ReportSpec", "Occurrence"):
        execute("lean", "-o", work / f"{module}.olean", f"{module}.lean", cwd=LIB)
    print("Model only. The transfer theorem requires a separate refinement proof.")
    audit(work, "MatchModel", "MatchModel.correct")
    audit(work, "ReportAction", "ReportAction.singleRequest", "ReportAction.noEarlyReply",
          "ReportAction.transfer")
    reject_untrusted_helpers(work)
    execute("lean", "Checks.lean", cwd=LIB)
    exercise("fn done() -> Unit {} fn callDone() -> Bool { done(); true }", "callDone",
             [("", "true", "", ".scalar .bool 1")], work)
    exercise("fn yes() -> Bool { true }", "yes", [("", "true", "", ".scalar .bool 1")], work)
    branch = exercise("fn less(x: u8) -> Bool { if x < 42u8 { return true; } false }",
                      "less", [("41u8", "true", ".scalar .u8 41", ".scalar .bool 1"),
                               ("42u8", "false", ".scalar .u8 42", ".scalar .bool 0")], work)
    must_fail(branch.replace(".branch 2 1 2", ".branch 2 1 99"), work)
    exercise(r'fn last() -> u8 { b"\x00\xff"[1] }', "last",
             [("", "255u8", "", ".scalar .u8 255")], work)
    exercise("fn wrap(x: u32) -> u32 { wrappingAdd(x, 1u32) }", "wrap",
             [("4294967295u32", "0u32", ".scalar .u32 4294967295", ".scalar .u32 0")], work)
    exercise("fn square(x: u8) -> u8 { if x > 15u8 { return 0u8; } x * x }", "square",
             [("15u8", "225u8", ".scalar .u8 15", ".scalar .u8 225"),
              ("16u8", "0u8", ".scalar .u8 16", ".scalar .u8 0")], work)
    exercise("fn tens(x: u64) -> u64 { x / 10 % 10 }", "tens",
             [("18446744073709551615u64", "1u64", ".scalar .u64 18446744073709551615", ".scalar .u64 1")], work)
    for bits, target in [(64, []), (32, ["--target", "wasm32-wasip2"])]:
        low, high = -(1 << (bits - 1)), (1 << (bits - 1)) - 1
        signed = work / "signed.alu"
        signed.write_text(f"fn edge(low: Bool) -> Int {{ if low {{ return {low}; }} {high} }}")
        prove(export("edge", signed, *target), [
            (".scalar .bool 1", f".signed ({low})"), (".scalar .bool 0", f".signed {high}")], work)
    increment = "fn next(x: usize) -> usize { wrappingAdd(x, 1) }"
    exercise(increment, "next",
             [("4294967295", "4294967296", ".scalar .usize 4294967295",
               ".scalar .usize 4294967296")], work)
    (work / "wasm.alu").write_text(increment)
    wasm = export("next", work / "wasm.alu", "--target", "wasm32-wasip2")
    prove(wasm, [(".scalar .usize 4294967295", ".scalar .usize 0")], work)

    for file, item, cases in [
        ("websocket/src/handshake.alu", "validVersion",
         [(("",), False), (("0",), True), (("01",), False), (("13",), True),
          (("2x",), False), (("255",), True), (("256",), False), (("1000",), False)]),
        ("line.alu", "matches",
         [(("", ""), True), (("abc", "bc"), True), (("a", "ab"), False),
          (("aba", "bb"), False)]),
    ]:
        path = ROOT / "examples" / file
        original = (export("handshake.alu::validVersion", "--bin", "server", "--locked",
                           cwd=ROOT / "examples/websocket") if item == "validVersion"
                    else export(item, path))
        text = path.read_text()
        start = text.index(f"fn {item}(")
        function = text[start:text.index("\n}", start) + 2]
        exercise(function, item, [
            (", ".join(f'b"{s}"' for s in args), str(want).lower(),
             ", ".join(f".bytes {list(s.encode())}" for s in args),
             f".scalar .bool {int(want)}") for args, want in cases], work, original)
        if item == "validVersion":
            proof = (work / "Subject.lean").read_text()
            compile_graph(original, "Subject", work)
            project = ROOT / "examples/websocket/verify"
            compile_graph((project / "Specification.lean").read_text(), "Specification", work)
            audit(work, "Version", "Version.rejectLongVersion", lib=project,
                  requirement="example : Specification.rejectLongVersion Subject.program "
                              ":= Version.rejectLongVersion")
            must_fail(proof.replace(".binary .le ", ".binary .lt "), work)
    cursor(work)
    arguments(work)
    lending_caller(work)
    lending_cursor(work)
    reader(work)
    scan(work)
    storage(work)
    reads(work)
    split_lines(work)
    stream(work)
    writes(work)
    ready_writes(work)
    results(work)
    report(work)
    print("Lean, interpreter and native code agree on 123 cases. "
          "Lean and native tasks agree on three single-writer and five paired writeAllWhenReady "
          "runs and detect busy retry, wrong suffixes and writes after cancellation. "
          "The wasm32 width check passed. Lean rejected 31 mutations, stopped five invalid accesses "
          "and blocked two oversized read replies.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(directory))
