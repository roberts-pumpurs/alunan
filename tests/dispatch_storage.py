"""Replay allocation, per-peer replies and release across native slot reuse."""

import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from admission_ir import atomics, compile_ir, native_compiler
from dispatch import (
    APP,
    ROOT,
    VERIFY,
    accounting,
    compile_models,
    fields,
    history,
    instrument,
    observations,
    once,
    trace,
)


def observe_storage(source):
    prepared = "if (prepare_task(free_slot, (size_t)page)) {"
    source = once(
        source,
        prepared,
        prepared
        + r"""
        fprintf(stderr, "allocate %zu %td %d %zu %zu %zu\n", (size_t)pthread_self(),
                free_slot - tasks, free_slot->incoming.fd, (size_t)free_slot->mapping,
                (size_t)free_slot->task.base, (size_t)free_slot->mapping + free_slot->length);""",
    )
    release = "if (munmap(s->mapping, s->length))"
    return once(
        source,
        release,
        r"""fprintf(stderr, "release %zu %u %zu %zu\n", (size_t)pthread_self(), i,
                (size_t)s->mapping, (size_t)s->mapping + s->length);
        """
        + release,
    )


def misroute(source):
    # Send the four bytes of the binary echo to the first peer instead.
    return once(
        source,
        "ssize_t n = send(s->fd, bytes.data, request, 0);",
        """static int first, redirect;
    if (observed_id[current_task - tasks] == 0) first = s->fd;
    if (bytes.data[0] == 130) redirect = 4;
    ssize_t n = send(redirect ? first : s->fd, bytes.data, request, 0);
    if (redirect && n > 0) redirect -= n;""",
    )


def observation(row):
    kind, *args = row
    if kind == "read":
        return f".read {fields(args)}"
    return f".{kind} " + " ".join(args)


def run(work, name, source):
    log, storage = [], []
    records = trace(work / name, source, admission=log, storage=storage)
    observed = accounting(log)
    bindings = {}
    definitions = []
    for i, (actor, place, frame, wire, out, entry, result, _) in enumerate(records):
        bindings.setdefault(actor, place)
        definitions.append(
            f"def s{i} : Sample := ⟨{actor}, {fields(place)}, .{frame}, "
            f"{wire}, {out}, {fields(entry)}, {fields(result)}⟩"
        )
    for actor, place in bindings.items():
        definitions.append(f"def b{actor} : Binding := {fields(place)}")

    actions = []
    index = 0
    for kind, _, _, actor, *_ in observed[-1]:
        if kind == "start":
            actions.append(f".admit b{actor}")
        elif kind == "free":
            actions.append(f".retire b{actor}")
        elif kind == "park":
            recipient = records[index][-1]
            dest = "none" if recipient is None else f"(some {recipient})"
            actions.append(f".frame s{index} {dest}")
            index += 1
    assert index == len(records)
    definitions.append("def actions : List Action := [" + ", ".join(actions) + "]")
    definitions.append(
        "def log : List Storage.Observation := [\n  "
        + ",\n  ".join(map(observation, storage))
        + "]"
    )
    definitions.append(history("native", observed))
    return "\n".join(definitions), records


def check(work):
    raw = subprocess.check_output(
        [ROOT / "target/debug/alunan", "dump-c", "--locked", "--bin", "server"],
        cwd=APP,
        text=True,
    )
    code = atomics(compile_ir(work, native_compiler(), raw))
    source = observe_storage(instrument(raw))
    good, records = run(work, "server", source)
    bad, wrong = run(work, "wrong", misroute(source))
    assert records[5][-1] == 3 and wrong[5][-1] == 0
    assert [r[4] for r in records] == [r[4] for r in wrong]
    (work / "ObservedStorage.lean").write_text(f"""import Storage
open Dispatch Scheduler
set_option maxHeartbeats 4000000
def nativeCode : Admission.Atomics := {code}

namespace Live
{good}

theorem nativeRun : Storage.accepts native log actions = true := by decide +kernel
theorem execution : Storage.Verified native log actions := Storage.refines nativeRun

-- Probe the first failing action so a later close cannot mask a bad check.
def runs (xs : List Action) := (replay initial xs).isSome
def overlap := {{b0 with admission := b2.admission, slot := b2.slot, fd := b2.fd}}
example : overlap.valid ∧ runs [.admit b0, .admit b1, .admit overlap] = false := by decide +kernel

example : (replay initial (actions.take 6)).map (fun p =>
    p.live.length == 3 && p.live.all (fun b => FragmentCases.pending (p.pool b.admission))) =
    some true := by decide +kernel

-- Exercise a changed descriptor even on hosts that immediately reuse the old number.
def fresh := {{b3 with fd := b0.fd + b1.fd + b2.fd + 1}}
def changed := actions.take 7 ++ [.admit fresh]
example : runs (changed ++ [.frame {{s3 with storage := fresh}} none]) = true ∧
          runs (changed ++ [.frame {{s3 with storage := {{fresh with fd := b1.fd}}}} none]) = false :=
  by decide +kernel
def reusedSlot := actions.take 8
example : runs (reusedSlot ++ [.frame {{s5 with actor := 1, storage := b1}} (some 1)]) = false :=
  by decide +kernel
example : runs (actions.take 7 ++ [.admit b1]) = false := by decide +kernel
example : runs (reusedSlot ++ [.retire b1]) = false := by decide +kernel
example : Storage.accepts native (log.drop 1) actions = false := by decide +kernel
example : Storage.accepts native log.dropLast actions = false := by decide +kernel
end Live

namespace Wrong
{bad}
example : Storage.accepts native log actions = false ∧
          Storage.accepts native log (actions.set 10 (.frame s5 (some 3))) = true :=
  by decide +kernel
end Wrong

#print axioms Dispatch.disjoint
#print axioms Dispatch.admission
#print axioms Dispatch.frameStep
#print axioms Dispatch.finish
#print axioms Dispatch.untouched
#print axioms Dispatch.retirement
#print axioms Dispatch.staysRetired
#print axioms Live.execution
""")


def main(work):
    check(work)
    env = compile_models(work)
    shutil.copy(VERIFY / "Storage.lean", work)
    subprocess.run(
        ["lean", "-o", "Storage.olean", "Storage.lean"], cwd=work, env=env, check=True
    )
    result = observations(work, env, "ObservedStorage.lean")
    audits = re.findall(r"depends on axioms: \[(.*)\]", result.stdout)
    assert len(audits) == 8
    for axioms in audits:
        assert set(axioms.split(", ")) <= {"propext", "Classical.choice", "Quot.sound"}
    print("Checked three live peers, reuse, storage bounds and per-peer output.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(directory))
