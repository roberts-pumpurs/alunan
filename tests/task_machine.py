"""Run python3 -Bu tests/task_machine.py with Lean 4.36.0 and a debug alunan build."""

import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

from lean import LIB, ROOT, execute

PACKAGE = ROOT / "examples/task-graph"
CALLER = PACKAGE / "tests/caller"
ALUNAN = Path(os.environ.get("ALUNAN", ROOT / "target/debug/alunan")).resolve()
LEAN = os.environ.get("LEAN", "lean")


def compile_module(work, module):
    execute(LEAN, "-DwarningAsError=true", "-o", f"{module}.olean", f"{module}.lean", cwd=work)


def extract(work, package, item):
    graph = execute(ALUNAN, "dump-lean", "--machine", "--item", item, "--locked",
                    cwd=package / "tests/caller")
    # Tie the two checked definitions to the source file, including the private method.
    schedule = (package / "src/schedule.alu").resolve()
    source = schedule.read_bytes()
    definitions = {}
    file = None
    for line in graph.splitlines():
        if line.startswith("-- file "):
            file = Path(os.fsdecode(bytes(json.loads(line.removeprefix("-- file "))))).resolve()
        if line.startswith("-- def ") and file == schedule:
            index, start, end = map(int, line.split()[2:])
            definitions[index] = source[start:end].split(b"(")[0]
    if definitions != {0: f"fn {item}".encode(), 1: b"fn marker"}:
        raise AssertionError(f"unexpected schedule definitions {definitions}")
    (work / "MachineRoot.lean").write_text(graph)
    compile_module(work, "MachineRoot")
    compile_module(work, "TaskCases")


def check(work, item, *theorems):
    extract(work, PACKAGE, item)
    module = f"Task{item.title()}"
    compile_module(work, module)
    checks = "".join(f"#audit_proof {module}.{name}\n" for name in theorems)
    (work / "Check.lean").write_text(
        f"import Audit\nimport {module}\n#audit_proof Subject.checked\n"
        f"#audit_proof Subject.machine_agrees\n#audit_proof TaskCases.callsMarker\n{checks}"
        "#eval IO.println (toString TaskCases.states)\n"
        f"#eval IO.println (toString ({module}.observations.getD []))\n")
    output = execute(LEAN, "Check.lean", cwd=work)
    audit, states, observations = output.rstrip().rsplit("\n", 2)
    print(audit)
    return json.loads(states), json.loads(observations)


def mutation(work, item, before, after, counterexample):
    package = work / item
    shutil.copytree(PACKAGE, package, ignore=shutil.ignore_patterns("target"))
    schedule = package / "src/schedule.alu"
    source = schedule.read_text()
    if source.count(before) != 1:
        raise AssertionError(f"expected a single {before}")
    schedule.write_text(source.replace(before, after))
    extract(work, package, item)
    # First prove what the mutant returned and wrote. Then require the original
    # claim to fail on that freshly exported program.
    (work / "Witness.lean").write_text(
        f"import TaskCases\nopen TaskCases\ntheorem witness : {counterexample} := by decide +kernel\n")
    compile_module(work, "Witness")
    (work / "Check.lean").write_text("import Audit\nimport Witness\n#audit_proof witness\n")
    print(execute(LEAN, "Check.lean", cwd=work).strip())
    output = execute(LEAN, f"Task{item.title()}.lean", cwd=work, status=1)
    if output.count("error:") != 1 or "is false" not in output:
        raise AssertionError(f"expected a false proposition for {item}\n{output}")


def check_drain(binary):
    graph = "verify build test;build;test;docs"
    start = [graph, ">build", ">test", "cancel"]
    execute(ALUNAN, "build", "--locked", "-o", binary, cwd=CALLER)
    for events, status in [
        (["wait", "+test", "wait", "+build", "done"], 0),
        (["wait", "-build", "wait", "+test", "done"], 0),
        ([">docs"], 7),
        (["+build", "+test", ">verify"], 7),
    ]:
        for command in ([ALUNAN, "run", "--locked", "--"], [binary]):
            run = subprocess.run([*command, *start, *events], cwd=CALLER, capture_output=True)
            if run.returncode != status or run.stdout or run.stderr:
                raise AssertionError(f"expected exit {status}, got {run}")


def compare(work, cases):
    package = work / "probe"
    shutil.copytree(PACKAGE, package, ignore=shutil.ignore_patterns("target"))
    caller = package / "tests/caller"
    shutil.copy(LIB / "task-machine.alu.in", caller / "src/main.alu")
    binary = work / "observe"
    execute(ALUNAN, "build", "--locked", "-o", binary, cwd=caller)
    data = b"".join(bytes([len(req)]) + req for req, _ in cases)
    for command in ([ALUNAN, "run", "--locked"], [binary]):
        run = subprocess.run(command, cwd=caller, input=data, capture_output=True, check=True)
        at = 0
        for request, want in cases:
            end = at + len(request) - 1
            got = run.stdout[at:end]
            if got != want:
                raise AssertionError(f"{command} on {request!r} expected {want!r}, got {got!r}")
            at = end
        if run.stdout[at:] or run.stderr:
            raise AssertionError(f"unexpected output: {run}")


def main(work):
    if "version 4.36.0," not in execute(LEAN, "--version"):
        raise RuntimeError("select leanprover/lean4:v4.36.0")
    os.environ["LEAN_PATH"] = str(work)
    for module in ("Alunan", "Audit", "TaskCases", "TaskCancel", "TaskFinish"):
        shutil.copy(LIB / f"{module}.lean", work)
    compile_module(work, "Alunan")
    compile_module(work, "Audit")
    states, cancelled = check(work, "cancel", "pendingOnly")
    inputs, finished = check(work, "finish", "runningOnly", "invalidOutcome")
    if states != inputs or len(set(map(bytes, states))) != 33:
        raise AssertionError("expected the same 33 distinct states for cancel and finish")
    cases = []
    for state, cancel, calls in zip(states, cancelled, finished, strict=True):
        if len(calls) != 2 * (len(state) + 1):
            raise AssertionError(f"incomplete finish results for {state}")
        cases.append((b"C\0" + bytes(state), bytes(cancel)))
        for task in range(len(state) + 1):
            for outcome, op in enumerate((b"S", b"F")):
                cases.append((op + bytes([task]) + bytes(state), bytes(calls[2 * task + outcome])))
    compare(work, cases)
    check_drain(work / "drain")
    mutation(work, "cancel", "state[task] = State.Cancelled.marker()",
             "state[task] = State.Failed.marker()", "cancel [0, 1] = some (.scalar .unit 0, [3, 1])")
    mutation(work, "finish", "Outcome.Failed => State.Failed.marker()",
             "Outcome.Failed => State.Succeeded.marker()", "finish [0, 1] 1 1 = some (.scalar .bool 1, [0, 2])")
    print(f"Lean, interpreter and native code agree on {len(cases)} calls. "
          "Both engines passed four cancellation schedules. Lean rejected both wrong writes.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(directory))
