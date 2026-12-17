"""Check interleaved native server observations with verification/Dispatch.lean."""

import os
import re
import select
import shutil
import socket
import subprocess
import tempfile
from contextlib import ExitStack
from pathlib import Path

from stream_replay import connect

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "examples/websocket"
VERIFY = ROOT / "verification"
REQUEST = (
    b"GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\n"
    b"Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n"
    b"Sec-WebSocket-Version: 13\r\n\r\n"
)
SCHEDULE = [
    (0, "StartText", 1, b"a"),
    (1, "StartBinary", 2, b"a"),
    (0, "Ping", 137, b"?"),
    (1, "Continue", 0, b""),
    (0, "Continue", 0, b""),
    (1, "Ping", 137, b"?"),
    (1, "Finish", 128, b"b"),
    (0, "Finish", 128, b"b"),
]


def once(source, old, new):
    assert source.count(old) == 1, old
    return source.replace(old, new)


def instrument():
    source = subprocess.check_output(
        [ROOT / "target/debug/alunan", "dump-c", "--locked", "--bin", "server"],
        cwd=APP,
        text=True,
    )
    count = "static size_t Threads_count(void *ctx) {"
    source = once(source, count, count + " return PROBE_WORKERS;")
    marker = "static void start_connection(int index) {"
    source = once(
        source,
        marker,
        "static _Thread_local Task *observed;\nstatic _Thread_local size_t sent[MAX_STREAMS];\n"
        + "static _Atomic unsigned serial;\nstatic _Thread_local unsigned observed_id[MAX_STREAMS];\n"
        + marker
        + r"""
  observed_id[index] = atomic_fetch_add(&serial, 1);
  fprintf(stderr, "start %u %zu %d %d\n", observed_id[index], (size_t)pthread_self(), index, tasks[index].incoming.fd);""",
    )
    # Locate the actual state, array and stream passed by Session.readPhase.
    (name,) = re.findall(
        r"Session\.readFrame at line .*\nstatic WideResult (f\d+)\(", source
    )
    ((call, stream, state, array),) = re.findall(
        rf"(v\d+ = {name}\(v\d+, (v\d+), (v\d+), (v\d+), .*?\);)", source
    )
    # Emit the address of the live fragment field and the actual array,
    # including in the shared-array mutant. Do not infer either from the slot.
    send = "ssize_t n = send(s->fd, bytes.data, request, 0);"
    source = once(
        source,
        send,
        send
        + """
    if (n > 0) {
      if (s != &current_task->incoming) abort();
      sent[current_task - tasks] += (size_t)n;
    }""",
    )
    source = once(
        source,
        call,
        rf"""{{
    sent[current_task - tasks] = 0;
    unsigned active = (unsigned){state}->f0;
    size_t used = {state}->f1, validated = {state}->f2;
    """
        + call
        + rf"""
    {{
      Task *t = current_task;
      if (observed) abort();
      observed = t;
      if (resolve_stream({stream}) != &t->incoming || {array}.len != 1048576)
        abort();
      fprintf(stderr, "frame %u %zu %td %d %zu %zu %zu %zu %zu %u %zu %zu %u %zu %zu %zu\n",
              observed_id[t - tasks], (size_t)pthread_self(), t - tasks, t->incoming.fd, (size_t)t->mapping, (size_t){array}.data,
              (size_t)t->task.base, (size_t)&{state}->f0,
              (size_t)t->mapping + t->length, active, used, validated,
              (unsigned){state}->f0, {state}->f1, {state}->f2, sent[t - tasks]);
#if PROBE_WORKERS == 2
      static _Thread_local int paused;
      if (!paused) {{
        char release;
        paused = 1;
        if (read(0, &release, 1) != 1) abort();
      }}
#endif
    }}
    }}""",
    )
    source = once(
        source,
        "current_task = NULL;",
        r"""
      if (current_task != s) abort();
      if (observed) {
        if (observed != s) abort();
        fprintf(stderr, "%s %u %zu %u %d\n", s->done ? "done" : "park", observed_id[i], (size_t)pthread_self(), i, s->incoming.fd);
        observed = NULL;
      }
      current_task = NULL;""",
    )
    return once(
        source,
        "s->mapping = NULL;",
        r"""
        s->mapping = NULL;
        fprintf(stderr, "free %u %zu %u\n", observed_id[i], (size_t)pthread_self(), i);""",
    )


def observe_admission(source, fail_first):
    source = once(
        source,
        "atomic_store(&admission_slots, slots);",
        'atomic_store(&admission_slots, slots); fprintf(stderr, "limit %ld\\n", slots);',
    )
    source = once(
        source,
        "return close(listener);",
        'fprintf(stderr, "final %ld\\n", atomic_load(&admission_slots)); return close(listener);',
    )
    source = once(source, "reserve_admission(void)", "reserve_admission(Task *slot)")
    source = once(source, "reserve_admission())", "reserve_admission(free_slot))")
    load = "long available = atomic_load(&admission_slots);"
    source = once(
        source,
        load,
        load
        + r"""
  fprintf(stderr, "observe %zu %td %ld\n", (size_t)pthread_self(), slot - tasks, available);
#if PROBE_WORKERS == 2
  // Both workers must use the same initial value before either can accept.
  static _Atomic unsigned arrived;
  if (atomic_fetch_add(&arrived, 1) == 0)
    while (atomic_load(&arrived) < 2) {}
#endif""",
    )
    cas = "atomic_compare_exchange_weak(&admission_slots, &available, available - 1)"
    source = once(
        source,
        f"if ({cas})\n      return 1;",
        f"""long expected = available;
    if ({cas}) {{
      fprintf(stderr, "reserve %zu %td %ld\\n", (size_t)pthread_self(), slot - tasks, available);
      return 1;
    }}
    fprintf(stderr, "retry %zu %td %ld %ld\\n", (size_t)pthread_self(), slot - tasks, available, expected);""",
    )
    release = "atomic_fetch_add(&admission_slots, 1);"
    for marker, event, index in [
        ("if (free_slot->incoming.fd < 0)", "rollback", "free_slot - tasks"),
        ("s->mapping = NULL;", "retire", "s - tasks"),
    ]:
        # Keep the actual fetch-add on each path. Its return is the old value.
        at = source.index(release, source.index(marker))
        source = (
            source[:at]
            + f"""{{
          long old = {release}
          fprintf(stderr, "{event} %zu %td %ld\\n", (size_t)pthread_self(), {index}, old);
        }}"""
            + source[at + len(release) :]
        )
    if fail_first:
        source = once(
            source,
            "int fd = accept(listener, NULL, NULL);",
            """static int retry;
      int fd = retry++ ? accept(listener, NULL, NULL) : (errno = ENFILE, -1);""",
        )
    return source


def accounting(log, records, failed):
    (start, limit), *events, (stop, final) = log
    assert start == "limit" and stop == "final", log
    if failed:
        assert [e[0] for e in events if e[0] not in ("observe", "retry")][:2] == [
            "reserve",
            "rollback",
        ], events
    else:
        assert any(e[0] == "retry" and e[3] != e[4] for e in events), events
    places = {row[0]: tuple(row[1][1:3]) for row in records}
    assert sorted(places.values()) == sorted(
        (int(w), int(s)) for kind, w, s, *_ in events if kind == "retire"
    )

    # A worker can be preempted between the atomic operation and fprintf.
    # Find a merge of the per-worker logs consistent with every old value.
    streams = {}
    for kind, worker, slot, old, *extra in events:
        if kind == "retry":
            (expected,) = extra
            action = f"(.retry {int(expected)})"
        elif kind in ("rollback", "retire"):
            action = ".release"
        else:
            assert kind in ("observe", "reserve")
            action = "." + kind
        streams.setdefault(worker, []).append((action, worker, slot, int(old)))

    def merge(free, remaining):
        if not remaining:
            return []
        for stream in streams.values():
            if not stream or stream[0][-1] != free:
                continue
            change = stream.pop(0)
            delta = {".reserve": -1, ".release": 1}.get(change[0], 0)
            tail = merge(free + delta, remaining - 1)
            stream.insert(0, change)
            if tail is not None:
                return [change, *tail]
        return None

    path = merge(int(limit), len(events))
    assert path is not None, log
    return limit, final, path


def masked(header, data):
    mask = bytes([37, 83, 91, 17])
    return (
        bytes([header, 128 + len(data)])
        + mask
        + bytes(x ^ y for x, y in zip(data, mask))
    )


def trace(binary, source, reuse=False, parallel=False, admission=None):
    if admission is not None:
        source = observe_admission(source, fail_first=reuse)
    subprocess.run(
        ["cc", "-std=c11", "-O1", "-x", "c", "-", "-o", binary],
        input=f"#define PROBE_WORKERS {2 if parallel else 1}\n" + source,
        text=True,
        check=True,
    )
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        host, port = probe.getsockname()
    env = {k: v for k, v in os.environ.items() if not k.startswith("ALUNAN_")}
    env.update(ALUNAN_THREADS="all", ALUNAN_LISTEN=f"{host}:{port}")
    with (
        subprocess.Popen(
            [binary], env=env, stdin=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0
        ) as server,
        ExitStack() as stack,
    ):

        def read():
            while True:
                assert select.select([server.stderr], [], [], 5)[0], "no dispatch"
                line = server.stderr.readline().decode().split()
                assert line, server.poll()
                if line[0] not in (
                    "limit",
                    "observe",
                    "retry",
                    "reserve",
                    "rollback",
                    "retire",
                    "final",
                ):
                    return line
                admission.append(line)

        def sample(binding):
            row = read()
            assert row[:5] == ["frame", *binding], row
            return list(map(int, row[1:]))

        peers, bindings, records = [], [], []

        def admit():
            peer = stack.enter_context(connect(server, (host, port)))
            peers.append(peer)
            peer.sendall(REQUEST)
            response = b""
            while not response.endswith(b"\r\n\r\n"):
                chunk = peer.recv(256)
                assert chunk
                response += chunk
            assert response.startswith(b"HTTP/1.1 101 ")
            event, actor, worker, slot, fd = read()
            assert event == "start" and int(actor) == len(bindings)
            bindings.append([actor, worker, slot, fd])

        def retire(actor):
            peer, binding = peers[actor], bindings[actor]
            peer.sendall(masked(136, b"\x03\xe8"))
            sample(binding)
            assert read() == ["done", *binding]
            assert read() == ["free", *binding[:3]]
            assert peer.recv(4, socket.MSG_WAITALL) == b"\x88\x02\x03\xe8"
            assert peer.recv(1) == b""
            peer.close()

        def dispatch(actor, frame, header, data):
            wire = masked(header, data)
            peers[actor].sendall(wire)
            row = sample(bindings[actor])
            if not (parallel and len(records) < 2):
                assert read() == ["park", *bindings[actor]]
            size = row[-1]
            assert size <= 125
            output = peers[actor].recv(size, socket.MSG_WAITALL) if size else b""
            records.append(
                (actor, row[:9], frame, list(wire), list(output), row[9:12], row[12:15])
            )

        try:
            for step in SCHEDULE[:2]:
                admit()
                dispatch(*step)
            if parallel:
                # The first worker is paused inside the first task. A second
                # worker must have admitted the other peer before either resumes.
                assert bindings[0][1] != bindings[1][1]
                assert bindings[0][2] == bindings[1][2]
                assert server.stdin.write(b"xx") == 2
                assert sorted([read(), read()]) == [["park", *b] for b in bindings]
            if reuse:
                retire(0)
                admit()
                assert bindings[2][1:3] == bindings[0][1:3]
                dispatch(2, "StartBinary", 2, b"a")
                dispatch(1, "Ping", 137, b"?")
                dispatch(2, "Finish", 128, b"b")
                dispatch(1, "Finish", 128, b"b")
                retire(2)
            else:
                for step in SCHEDULE[2:]:
                    dispatch(*step)
                retire(0)
            retire(1)
            server.terminate()
            assert server.wait(timeout=5) == 0
            if admission is not None:
                admission.extend(line.decode().split() for line in server.stderr)
            return records
        finally:
            if server.poll() is None:
                server.kill()


def fields(values):
    return "⟨" + ", ".join(map(str, values)) + "⟩"


def samples(records):
    rows = ",\n".join(
        f"  ⟨{i}, {fields(place)}, .{frame}, {wire}, {out}, {fields(entry)}, {fields(result)}⟩"
        for i, place, frame, wire, out, entry, result in records
    )
    return f"[\n{rows}]"


def witness(records):
    a, b = [fields(row[1]) for row in records[:2]]
    return f"accepts {a} {b} {samples(records)}"


def recycled(records):
    a, b, c = [fields(row[1]) for row in records[:3]]
    return f"reuse {a} {b} {c} {samples(records[:2])} {samples(records[2:])}"


def check(work):
    source = instrument()
    records = trace(work / "server", source)
    # Both tasks stay live until the last frame. Redirect only the second
    # message buffer. Identical payloads make this invisible on the wire.
    ((allocation, pointer),) = re.findall(
        r"(uint8_t \*(storage_v\d+) = frame \+ 0;\n    next_frame = frame \+ 1048576;)",
        source,
    )
    shared = once(
        source,
        allocation,
        allocation
        + f"""
    static uint8_t *first;
    if (!first) first = {pointer};
    {pointer} = first;""",
    )
    alias = trace(work / "shared", shared)
    assert [r[4] for r in alias] == [r[4] for r in records]
    # Mutate only the binary message constructor, keeping dispatch intact.
    (body,) = re.findall(r"binaryMessage at line [^\n]+\n(.*?)\n}", source, re.DOTALL)
    wrong = trace(
        work / "text", once(source, body, once(body, "UINT64_C(2)", "UINT64_C(1)"))
    )
    assert wrong[-2][4] == [129, 2, 97, 98]
    parallel_log, reuse_log = [], []
    dual = trace(work / "dual", source, parallel=True, admission=parallel_log)
    # Erase the worker distinction. All other fields, including mappings
    # and descriptors, still differ between the live connections.
    merged = [
        (actor, [place[0], dual[0][1][1], *place[2:]], *rest)
        for actor, place, *rest in dual
    ]
    recycled_run = trace(work / "reuse", source, reuse=True, admission=reuse_log)
    limit, final, changes = accounting(parallel_log, dual, False)
    capacity, end, retried = accounting(reuse_log, recycled_run, True)

    def history(rows):
        return (
            "["
            + ", ".join(
                f"⟨{action}, ({worker}, {slot}), {old}⟩"
                for action, worker, slot, old in rows
            )
            + "]"
        )

    rollback = next(i for i, e in enumerate(retried) if e[0] == ".release")
    wrong_slot = retried.copy()
    wrong_slot[rollback] = (".release", 0, 0, retried[rollback][-1])
    missing = retried[:rollback] + retried[rollback + 1 :]
    stale_load = [e for e in changes if not e[0].startswith("(.retry")]

    # Carry the previous text validation offset into the new binary reader.
    # Binary echo ignores that offset, so the replies alone still agree.
    (state,) = re.findall(r"unsigned active = \(unsigned\)(v\d+)->f0;", source)
    marker = f"unsigned active = (unsigned){state}->f0;"
    stale = once(
        source,
        marker,
        f"if (observed_id[current_task - tasks] == 2 && !{state}->f1) {state}->f2 = 1;\n    "
        + marker,
    )
    leaked = trace(work / "stale", stale, reuse=True)
    assert leaked[2][5] == [0, 0, 1]
    assert [r[4] for r in leaked] == [r[4] for r in recycled_run]
    # Try attributing the final continuation to the retired admission.
    retired = recycled_run.copy()
    retired[4] = (0, retired[0][1], *retired[4][2:])
    (work / "Observed.lean").write_text(f"""import Dispatch
import Admission
open Dispatch Admission
set_option maxHeartbeats 4000000
theorem parallelBudget : balanced {limit} {final} {history(changes)} = true := by decide +kernel
theorem retryBudget : balanced {capacity} {end} {history(retried)} = true := by decide +kernel
#print axioms Admission.prefixes
#print axioms Admission.restored
#print axioms parallelBudget
#print axioms retryBudget
example : balanced {limit} {final} {history(changes[:-1])} = false := by decide +kernel
-- Returning the wrong slot preserves all the counter values.
example : balanced {capacity} {end} {history(wrong_slot)} = false := by decide +kernel
example : balanced {capacity} {end} {history(missing)} = false := by decide +kernel
example : balanced {limit} {final} {history(stale_load)} = false := by decide +kernel
theorem observed : {witness(records)} = true := by decide +kernel
theorem execution : {witness(records).replace("accepts", "Verified")} := refines observed
#print axioms execution
theorem parallelRun : {witness(dual)} = true := by decide +kernel
theorem parallelExecution : {witness(dual).replace("accepts", "Verified")} := refines parallelRun
#print axioms parallelExecution
example : {witness(merged)} = false := by decide +kernel
theorem replacement : {recycled(recycled_run)} = true := by decide +kernel
theorem continued : {recycled(recycled_run).replace("reuse", "Reused")} := reused replacement
#print axioms continued
example : {recycled(leaked)} = false := by decide +kernel
example : {recycled(retired)} = false := by decide +kernel
example : {witness(alias)} = false := by decide +kernel
example : {witness(wrong)} = false := by decide +kernel
""")


def main(work):
    check(work)
    packages = VERIFY / "protocol/.lake/packages"
    paths = [work, *(p / ".lake/build/lib/lean" for p in sorted(packages.iterdir()))]
    env = dict(os.environ, LEAN_PATH=os.pathsep.join(map(str, paths)))
    for path in [
        VERIFY / "AlunanFinite.lean",
        APP / "model/Fragments.lean",
        APP / "model/FragmentCases.lean",
        VERIFY / "Dispatch.lean",
        VERIFY / "Admission.lean",
    ]:
        shutil.copy(path, work)
        subprocess.run(
            ["lean", "-o", path.stem + ".olean", path.name],
            cwd=work,
            env=env,
            check=True,
        )
    result = subprocess.run(
        ["lean", "Observed.lean"],
        cwd=work,
        env=env,
        text=True,
        stdout=subprocess.PIPE,
        check=False,
    )
    print(result.stdout)
    result.check_returncode()
    audits = re.findall(r"depends on axioms: \[(.*)\]", result.stdout)
    assert len(audits) == 7
    for axioms in audits:
        assert set(axioms.split(", ")) <= {"propext", "Classical.choice", "Quot.sound"}
    print(
        "Checked eight frames each on one and two workers, six across slot reuse. Checked contention, capacity and rollback. Rejected nine mutations."
    )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(directory))
