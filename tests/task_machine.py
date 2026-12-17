"""Run python3 -Bu tests/task_machine.py with Lean 4.36.0 and a debug alunan build."""

import json
import os
import shutil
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
    if "is false" not in output:
        raise AssertionError(f"expected a false proposition for {item}\n{output}")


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
    observations = []
    for state, cancel, calls in zip(states, cancelled, finished, strict=True):
        if len(calls) != 2 * (len(state) + 1):
            raise AssertionError(f"incomplete finish results for {state}")
        observations.extend(map(bytes, [cancel, *calls]))
    mutation(work, "cancel", "state[task] = State.Cancelled.marker()",
             "state[task] = State.Failed.marker()", "cancel [0, 1] = some (.scalar .unit 0, [3, 1])")
    mutation(work, "finish", "Outcome.Failed => State.Failed.marker()",
             "Outcome.Failed => State.Succeeded.marker()", "finish [0, 1] 1 1 = some (.scalar .bool 1, [0, 2])")
    return list(map(bytes, states)), observations


if __name__ == "__main__":
    from task_engines import compare

    with tempfile.TemporaryDirectory() as directory:
        cases, results = main(Path(directory))
    compare(CALLER, ALUNAN, cases, results)
