"""Replay allocation, per-peer replies and release across native slot reuse."""

import os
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
    sample_term,
    trace,
)


def observe_storage(source):
    prepared = "if (prepare_task(free_slot, reactor.page)) {"
    source = once(
        source,
        prepared,
        prepared
        + r"""
        fprintf(stderr, "allocate %zu %td %d %zu %zu %zu\n", (size_t)pthread_self(),
                free_slot - tasks, free_slot->incoming.fd, (size_t)free_slot->mapping,
                (size_t)free_slot->task.base, (size_t)free_slot->mapping + free_slot->length);""",
    )
    release = "if (munmap(s->mapping, s->length) || failed)"
    return once(
        source,
        release,
        r"""fprintf(stderr, "release %zu %u %zu %zu\n", (size_t)pthread_self(), (unsigned)index,
                (size_t)s->mapping, (size_t)s->mapping + s->length);
        """
        + release,
    )


def mutate_echo(source, change):
    # Save the binary echo and alter only the following text echo on that socket.
    return once(
        source,
        "ssize_t n = send(s->fd, bytes.data, request, 0);",
        """static int first, opcode;
    static uint8_t previous[5];
    int fd = s->fd;
    const uint8_t *data = bytes.data;
    size_t index = current_task - tasks, offset = sent[index];
    if (observed_id[index] == 0) first = fd;
    if (observed_id[index] == 3) {
      if (!offset) opcode = data[0];
      if (opcode == 130 || opcode == 129) {
        if (offset + request > sizeof previous) abort();
        if (opcode == 130) memcpy(previous + offset, data, request);
        else { """
        + change
        + """ }
      }
    }
    ssize_t n = send(fd, data, request, 0);""",
    )


def corrupt_after_ping(source):
    (array,) = re.findall(r"\|\| (v\d+)\.len != 1048576", source)
    marker = "observed = t;"
    return once(
        source,
        marker,
        marker
        + f"""
      if (used == 125 && sent[t - tasks] == 127) {array}.data[124] ^= 1;""",
    )


def forget_offset(source, *, inherit=False):
    (append,) = re.findall(r"MessageState\.append at line .*?\n\}", source, re.DOTALL)
    ((update, count),) = re.findall(
        r"(v\d+ = v\d+ \+ (v\d+);[^\n]*\n    v\d+->f2 = v\d+;)", append
    )
    # Store only the new count, or force the retired sender's offset on admission 2.
    value = r"observed_id[current_task - tasks] == 2 ? 1 : \1" if inherit else count
    return once(source, update, re.sub(r"->f2 = (v\d+);", f"->f2 = {value};", update))


def observation(row):
    kind, *args = row
    if kind == "read":
        return f".read {fields(args)}"
    return f".{kind} " + " ".join(args)


def run(work, name, source, *, split=False, replacement=None, schedule=None):
    log, storage = [], []
    records = trace(
        work / name,
        source,
        admission=log,
        storage=storage,
        split=split,
        replacement=replacement,
        schedule=schedule,
    )
    observed = accounting(log, parallel=replacement is not None)
    bindings = {}
    definitions = []
    samples = []
    for i, record in enumerate(records):
        actor, place = record[:2]
        bindings.setdefault(actor, place)
        if schedule is None:
            definitions.append(f"def s{i} : Sample := {sample_term(*record[:-2])}")
        else:
            term = sample_term(*record[:-2], capture=work / f"{name}-{i}")
            samples.append(f"  let s{i} : Sample := {term}")
    for actor, place in bindings.items():
        definitions.append(f"def b{actor} : Binding := {fields(place)}")

    actions = []
    index = 0
    # The first pair can park in either order. Match samples at readFrame return.
    for kind, _, _, actor, *_ in observed[-1]:
        if kind == "start":
            actions.append(f".admit b{actor}")
        elif kind == "frame":
            # Normal close exchanges are checked by retire and have no Sample.
            if index == len(records) or records[index][0] != actor:
                actions.append(f".retire b{actor}")
                continue
            reject, recipient = records[index][-2:]
            if reject:
                actions.append(f".retire b{actor} (some (s{index}, {recipient}))")
            else:
                dest = "none" if recipient is None else f"(some {recipient})"
                actions.append(f".frame s{index} {dest}")
            index += 1
    assert index == len(records)
    steps = "[" + ", ".join(actions) + "]"
    if samples:
        definitions.append("def actions : IO (List Action) := do")
        definitions.extend(samples)
        definitions.append("  return " + steps)
    else:
        definitions.append("def actions : List Action := " + steps)
    definitions.append(
        "def log : List Storage.Observation := [\n  "
        + ",\n  ".join(map(observation, storage))
        + "]"
    )
    definitions.append(history("native", observed))
    counters = [
        (kind, value)
        for kind, _, _, value, *_ in observed[-1]
        if kind in ("reserve", "retire", "rollback")
    ]
    return "\n".join(definitions), records, (observed[:2], counters)


def replacement_run(work, source, text, worker):
    if worker == "retired":
        name, placement = "SplitReuse", "replaces b0 b1 b2"
    else:
        name, placement = "SplitLive", "b2.worker = b1.worker ∧ b2.slot ≠ b1.slot"
    dual, peers, _ = run(work, name, source, replacement=worker)
    assert [r[2:] for r in peers[:9]] == [r[2:] for r in text[:9]]
    assert peers[10][4] == text[10][4]
    assert peers[11][5:7] == ([1, 3, 2], [1, 5, 5])
    assert peers[12][5:7] == ([1, 5, 5], [1, 6, 6])
    assert peers[13][5] == [0, 0, 0]
    assert peers[16][4] == list(b"\x81\x06" + "bc€!".encode())
    assert peers[17][4] == list(b"\x81\x08" + "new🌍!".encode())
    assert peers[19][4] == text[11][4]
    assert [r[-1] for r in peers[10:]] == [0, None, None, None, 1, None, 1, 2, None, 1]
    inherited, stale_offset, _ = run(
        work,
        name + "-inherited",
        forget_offset(source, inherit=True),
        replacement=worker,
    )
    assert stale_offset[13][6] == [1, 4, 1]
    assert [(r[4], r[-1]) for r in stale_offset] == [(r[4], r[-1]) for r in peers]
    return f"""
namespace {name}
{dual}
theorem nativeRun : Storage.accepts native log actions = true := by decide +kernel
theorem execution : Storage.Verified native log actions ∧
    Storage.Isolated (actions.take 12) [.frame s11 none] [.frame s12 none]
      b0 b1 b2 (some (s10, 0)) s13 none ∧
    b0.worker ≠ b1.worker ∧ b0.slot = b1.slot ∧ {placement} ∧
    s10.result.validated = 1 ∧ s10.result.used = 2 ∧
    s11.storage = b1 ∧ s11.frame = .Continue ∧ s11.entry.validated = 2 ∧
    s11.result.validated = 5 ∧ s12.storage = b1 ∧ s12.frame = .Continue ∧
    s12.entry.validated = 5 ∧ s12.result.validated = 6 ∧
    s14.entry.validated = 6 ∧ s16.entry.validated = 6 ∧
    s13.result.validated = 3 ∧ s15.result.validated = 3 ∧ s17.entry.validated = 3 := by
  have ok := Storage.refines nativeRun
  exact ⟨ok, ok.replacement (after := actions.drop 17) rfl (by decide +kernel)
    (by decide +kernel) (by simp [Action.affects, s12, b2]) rfl rfl, by decide +kernel⟩

-- Check dispatch directly so a mismatched log cannot explain rejection.
def admit (b : Binding) := Live.runs (actions.take 14 ++ [.admit b])
example : admit b2 = true ∧ admit {{b2 with admission := b0.admission}} = false ∧
    admit {{b2 with worker := b1.worker, slot := b1.slot}} = false := by decide +kernel
example : Live.runs (actions.take 17 ++ [.retire b0]) = false := by decide +kernel
example : Live.runs (actions.take 12 ++ [.retire b0 (some (s10, 1))]) = false := by decide +kernel

-- Change one observation at a time, keeping the entire scheduler and storage logs.
def change (i : Nat) (s : Sample) (dest : Option Nat) :=
  Storage.accepts native log (actions.set i (.frame s dest))
example : change 13 {{s11 with result := {{s11.result with validated := s11.entry.validated}}}}
    none = false := by decide +kernel
example : change 15 {{s12 with entry := {{s12.entry with validated := s11.entry.validated}}}}
    none = false := by decide +kernel
example : change 15 {{s12 with result := {{s12.result with validated := s12.entry.validated}}}}
    none = false := by decide +kernel
example : change 16 {{s13 with entry := {{s13.entry with validated := s10.result.validated}}}}
    none = false := by decide +kernel
example : change 17 {{s14 with entry := {{s14.entry with validated := s12.entry.validated}}}}
    (some 1) = false := by decide +kernel
example : change 17 {{s14 with entry := {{s14.entry with validated := s13.result.validated}}}}
    (some 1) = false := by decide +kernel
example : change 18 {{s15 with result := {{s15.result with validated := s14.result.validated}}}}
    none = false := by decide +kernel
example : change 20 {{s17 with output := s7.output}} (some 2) = false := by decide +kernel
example : change 17 s14 (some 2) = false := by decide +kernel
example : change 19 s16 (some 2) = false := by decide +kernel
example : change 20 s17 (some 1) = false := by decide +kernel

namespace Inherited
{inherited}
example : Storage.accepts native log actions = false := by decide +kernel
def restore (p : Progress) := {{p with validated := 3}}
def repaired := ((actions.set 16 (.frame {{s13 with result := restore s13.result}} none)).set 18
  (.frame {{s15 with entry := restore s15.entry, result := restore s15.result}} none)).set 20
  (.frame {{s17 with entry := restore s17.entry}} (some 2))
example : Storage.accepts native log repaired = true := by decide +kernel
end Inherited
end {name}
"""


def extended_lengths(work, source):
    data = bytes(range(256)) * 256
    schedule = [
        (0, "StartBinary", 2, data[:-2]),
        (1, "StartBinary", 2, data[::-1][:-1]),
        (0, "Finish", 128, b"?"),
        (0, "StartBinary", 2, data),
        (1, "Finish", 128, b"!"),
        (0, "Finish", 128, b""),
    ]
    good, records, counts = run(work, "wide", source, schedule=schedule)
    assert records[1][3][:4] == [2, 254, 255, 255]
    assert records[3][3][:10] == [2, 255, 0, 0, 0, 0, 0, 1, 0, 0]
    assert records[2][4][:4] == [130, 126, 255, 255]
    assert records[4][4][:10] == [130, 127, 0, 0, 0, 0, 0, 1, 0, 0]

    send = "ssize_t n = send(s->fd, bytes.data, request, 0);"
    mutant = once(
        source,
        send,
        """const uint8_t *data = bytes.data;
    uint8_t header[10];
    if (observed_id[current_task - tasks] == 1 && request == sizeof header &&
        data[0] == 130 && data[1] == 127) {
      memcpy(header, data, sizeof header);
      header[9] ^= 1;
      data = header;
    }
    ssize_t n = send(s->fd, data, request, 0);""",
    )
    bad, changed, totals = run(work, "bad-length", mutant, schedule=schedule)
    assert totals == counts
    # The binary capture keeps the bad header. Undo the bit only for comparison.
    changed[4][4][9] ^= 1
    assert [r[2:] for r in changed] == [r[2:] for r in records]

    return f"""
def readBytes (path : String) : IO (List Nat) := do
  return (← IO.FS.readBinFile path).data.toList.map UInt8.toNat

namespace Wide
{good}
#eval show IO Unit from do
  let xs ← actions
  unless Storage.accepts native log xs do throw (IO.userError "extended lengths")
  let some (Action.frame s dest) := xs[6]? | throw (IO.userError "expected finish")
  let change := fun output recipient =>
    Storage.accepts native log (xs.set 6 (.frame {{s with output}} recipient))
  if change s.output (some 0) then throw (IO.userError "wrong recipient")
  if change (s.output.set (10 + 65535) 0) dest then throw (IO.userError "wrong last byte")
end Wide

namespace BadLength
{bad}
#eval show IO Unit from do
  let xs ← actions
  if Storage.accepts native log xs then throw (IO.userError "wrong length")
  let some (Action.frame s dest) := xs[6]? | throw (IO.userError "expected finish")
  let fixed := xs.set 6 (.frame {{s with output := s.output.set 9 0}} dest)
  unless Storage.accepts native log fixed do throw (IO.userError "length repair")
end BadLength
"""


def check(work):
    raw = subprocess.check_output(
        [os.environ.get("ALUNAN", ROOT / "target/debug/alunan"), "dump-c", "--locked", "--bin", "server"],
        cwd=APP,
        text=True,
    )
    code = atomics(compile_ir(work, native_compiler(), raw))
    source = observe_storage(instrument(raw))
    good, records, counts = run(work, "server", source)
    stale, repeated, stale_counts = run(
        work, "stale", mutate_echo(source, "data = previous + offset;")
    )
    bad, wrong, wrong_counts = run(work, "wrong", mutate_echo(source, "fd = first;"))
    damaged, changed, damaged_counts = run(work, "damaged", corrupt_after_ping(source))
    assert counts == stale_counts == wrong_counts == damaged_counts
    assert records[2][6] == records[4][5] == records[4][6] == [1, 125, 125]
    assert records[4][4] == [138, 125, *range(255, 130, -1)]
    assert records[7][6] == records[12][5] == [1, 126, 126]
    assert records[11][3][:4] == [128, 254, 0, 126]
    assert records[11][4] == [129, 126, 0, 127, 97, *range(126)]
    assert records[12][4] == [129, 126, 0, 126, *range(125), 33]
    expected = [r[4].copy() for r in records]
    expected[12][4 + 124] ^= 1
    assert [r[4] for r in changed] == expected
    assert records[5][1] == records[6][1] == records[10][1]
    assert records[5][4] == list(b"\x82\x03abc")
    assert records[10][4] == list(b"\x81\x03new")
    assert records[10][-1] == repeated[10][-1] == 3 and wrong[10][-1] == 0
    assert repeated[10][4] == repeated[5][4] == records[5][4]
    assert [r[4] for r in records] == [r[4] for r in wrong]
    split, text, totals = run(work, "split", source, split=True)
    lost, reset, reset_totals = run(work, "lost", forget_offset(source), split=True)
    assert totals == reset_totals
    assert text[2][6] == [1, 3, 1] and reset[2][6] == [1, 3, 0]
    assert text[5][6] == [1, 6, 5]
    assert text[6][4] == list(b"\x82\x03a!b")
    assert text[7][4] == list(b"\x81\x08" + "a🌍€".encode())
    assert text[10][4] == text[11][4] == list(b"\x88\x02\x03\xef")
    assert [r[4] for r in text] == [r[4] for r in reset]
    (work / "ObservedStorage.lean").write_text(f"""import Storage
open Dispatch Scheduler
set_option maxHeartbeats 4000000
def nativeCode : Admission.Atomics := {code}

example : lengthBytes 128 65535 = [254, 255, 255] ∧
    lengthBytes 0 65536 = [127, 0, 0, 0, 0, 0, 1, 0, 0] := by decide +kernel

namespace Live
{good}

theorem nativeRun : Storage.accepts native log actions = true := by decide +kernel
theorem execution : Storage.Verified native log actions := Storage.refines nativeRun

-- Probe the first failing action so a later close cannot mask a bad check.
def runs (xs : List Action) := (replay initial xs).isSome
def overlap := {{b0 with admission := b2.admission, slot := b2.slot, fd := b2.fd}}
example : overlap.valid ∧ runs [.admit b0, .admit b1, .admit overlap] = false := by decide +kernel

example : (replay initial (actions.take 6)).map (fun p =>
    p.live.length == 3 && p.live.all (fun b => FragmentCases.pending (p.pool b.admission).state)) =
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

-- Keep the second header or payload while replaying the other part of the first echo.
def stalePayload := s10.output.take 2 ++ s5.output.drop 2
def staleOpcode := s5.output.take 1 ++ s10.output.drop 1
def second (s : Sample) := Storage.accepts native log (actions.set 15 (.frame s (some 3)))
example : second {{s10 with output := stalePayload}} = false := by decide +kernel
example : second {{s10 with output := staleOpcode}} = false := by decide +kernel
example : second s5 = false := by decide +kernel
example : runs (actions.take 11 ++ [.frame s5 (some 3)]) = false := by decide +kernel

-- The same live binding holds the prefix across slot reuse and the pong.
def holds (n : Nat) (data : List Nat) :=
  (replay initial (actions.take n)).any fun p =>
    decide (b2 ∈ p.live) && (p.pool b2.admission).data == data

theorem boundary : holds 6 s2.chunk ∧ holds 10 s2.chunk ∧ holds 17 (s2.chunk ++ s7.chunk) ∧
    s2.chunk.length = 125 ∧ s4.chunk.length = 125 ∧ s12.output.take 4 = [129, 126, 0, 126] :=
  by decide +kernel

def oversized := {{s4 with
  chunk := s11.chunk
  input := masked .Ping s11.chunk
  output := [138, 126] ++ s11.chunk}}
example : runs (actions.take 9 ++ [.frame oversized (some 2)]) = false := by decide +kernel
example : Storage.accepts native log (actions.set 17
    (.frame {{s12 with output := s12.output.set 3 125}} (some 2))) = false := by decide +kernel
example : Storage.accepts native log (actions.set 16
    (.frame {{s11 with input := s11.input.set 3 125}} (some 0))) = false := by decide +kernel
end Live

namespace Damaged
{damaged}
example : Storage.accepts native log actions = false ∧
          Storage.accepts native log (actions.set 17
            (.frame {{s12 with output := s12.output.set (4 + 124) 124}} (some 2))) = true :=
  by decide +kernel
end Damaged

namespace Stale
{stale}
example : Storage.accepts native log actions = false ∧
          Storage.accepts native log (actions.set 15
            (.frame {{s10 with output := Live.s10.output}} (some 3))) = true :=
  by decide +kernel
end Stale

namespace Wrong
{bad}
example : Storage.accepts native log actions = false ∧
          Storage.accepts native log (actions.set 15 (.frame s10 (some 3))) = true :=
  by decide +kernel
end Wrong

namespace Split
{split}
theorem nativeRun : Storage.accepts native log actions = true := by decide +kernel
theorem execution : Storage.Verified native log actions := Storage.refines nativeRun

-- Probe the first wrong frame before retirement can affect the outcome.
def change (i : Nat) (a : Action) := Live.runs (actions.take i ++ [a])
example : change 4 (.frame {{s2 with result := ⟨1, 3, 3⟩}} none) = false := by decide +kernel
example : change 7 (.frame {{s5 with entry := ⟨1, 3, 3⟩}} none) = false := by decide +kernel
example : change 9 (.frame {{s7 with output := s7.output.set 6 142}} (some 0)) = false :=
  by decide +kernel
example : change 12 (.frame {{s10 with output := [], result := ⟨1, 3, 1⟩}} none) = false :=
  by decide +kernel
example : change 13 (.frame {{s11 with output := [129, 3, 98, 226, 130]}} (some 1)) = false :=
  by decide +kernel
example : change 12 (.retire b0 (some ({{s10 with output := [136, 2, 3, 234]}}, 0))) = false :=
  by decide +kernel
example : change 13 (.retire b1 (some (s11, 0))) = false := by decide +kernel

-- The same truncated bytes must remain pending when FIN is clear.
def unfinished := {{s11 with frame := .Continue, input := s11.input.set 0 0, result := s11.entry}}
example : change 13 (.retire b1 (some (unfinished, 1))) = false ∧
    change 13 (.frame {{unfinished with output := [], result := ⟨1, 3, 1⟩}} none) = true :=
  by decide +kernel
end Split

namespace LostOffset
{lost}
example : Storage.accepts native log actions = false := by decide +kernel
def restore (p : Progress) := {{p with validated := 1}}
def repaired := (actions.set 4 (.frame {{s2 with result := restore s2.result}} none)).set 6
  (.frame {{s4 with entry := restore s4.entry, result := restore s4.result}} (some 0))
example : Storage.accepts native log
    (repaired.set 7 (.frame {{s5 with entry := restore s5.entry}} none)) = true := by decide +kernel
end LostOffset

{extended_lengths(work, source)}

{replacement_run(work, source, text, "retired")}
{replacement_run(work, source, text, "live")}

#print axioms Storage.firstText
#print axioms Storage.Verified.replacement
#print axioms SplitReuse.execution
#print axioms SplitLive.execution
#print axioms Dispatch.validPrefix
#print axioms Dispatch.textProgress
#print axioms Dispatch.textFinish
#print axioms Dispatch.invalidText
#print axioms Split.execution
#print axioms Dispatch.disjoint
#print axioms Dispatch.admission
#print axioms Dispatch.frameStep
#print axioms FragmentCases.finishOpcode
#print axioms Dispatch.inMessage
#print axioms Dispatch.finish
#print axioms Dispatch.nextMessage
#print axioms Dispatch.untouched
#print axioms Dispatch.retirement
#print axioms Dispatch.staysRetired
#print axioms Dispatch.liveOrRetired
#print axioms Dispatch.ping
#print axioms Live.boundary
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
    assert len(audits) == 23
    for axioms in audits:
        assert set(axioms.split(", ")) <= {"propext", "Classical.choice", "Quot.sound"}
    print(
        "Checked live storage, slot reuse and consecutive binary and text echoes. "
        "Checked 125-byte ping, extended lengths and corruption after pong. "
        "Replayed 65,535 and 65,536 bytes across peers and rejected a corrupt length. "
        "Checked split UTF-8, invalid continuation and truncated final closes. "
        "Checked live continuations before and after admission on both workers. "
        "Rejected a lost offset, stale bytes, opcode, frame and wrong recipient."
    )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(directory))
