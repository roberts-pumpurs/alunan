"""Check interleaved native server observations with verification/Scheduler.lean."""

import os
import re
import select
import shutil
import socket
import subprocess
import tempfile
from contextlib import ExitStack
from functools import partial
from pathlib import Path

from admission_ir import atomics, compile_ir, native_compiler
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


def instrument(source):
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
        fprintf(stderr, "%s %u %zu %u %d\n", s->done ? "done" : "park", observed_id[index], (size_t)pthread_self(), (unsigned)index, s->incoming.fd);
        observed = NULL;
      }
      current_task = NULL;""",
    )
    return once(
        source,
        "s->mapping = NULL;",
        r"""
        s->mapping = NULL;
        fprintf(stderr, "free %u %zu %u\n", observed_id[index], (size_t)pthread_self(), (unsigned)index);""",
    )


def observe_admission(source, fail_first):
    source = once(
        source,
        "atomic_store(&admission_slots, slots);",
        'atomic_store(&admission_slots, slots); fprintf(stderr, "limit %ld\\n", slots);',
    )
    source = once(
        source,
        "close(listener)",
        '(fprintf(stderr, "final %ld\\n", atomic_load(&admission_slots)), close(listener))',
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
        suffix, argument = (
            (" %u", ", observed_id[s - tasks]") if event == "retire" else ("", "")
        )
        source = (
            source[:at]
            + f"""{{
          long old = {release}
          fprintf(stderr, "{event} %zu %td %ld{suffix}\\n", (size_t)pthread_self(), {index}, old{argument});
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


TASK_EVENTS = {"start", "frame", "park", "done", "free"}


def event(line):
    kind, *args = line
    if kind in TASK_EVENTS:
        actor, worker, slot, *rest = map(int, args)
        if kind == "frame":
            # The fragment replay checks the progress fields and wire bytes.
            rest = rest[:6]
        return kind, worker, slot, actor, *rest
    assert kind in ("observe", "retry", "reserve", "rollback", "retire"), line
    return kind, *map(int, args)


def accounting(log, *, failed=False, parallel=False):
    (start, limit), *lines, (stop, final) = log
    assert start == "limit" and stop == "final", log
    events = tuple(event(line) for line in lines)
    if failed:
        assert [e[0] for e in events if e[0] not in ("observe", "retry")][:2] == [
            "reserve",
            "rollback",
        ], events
    if parallel:
        assert any(e[0] == "retry" and e[3] != e[4] for e in events), events

    # A worker can pause between an atomic operation and fprintf. Propose
    # an order by index, leaving the original observations intact for Lean.
    streams, tasks = {}, []
    for index, (kind, worker, *_) in enumerate(events):
        streams.setdefault(worker, []).append(index)
        if kind in TASK_EVENTS:
            tasks.append(index)

    def merge(free, remaining, task):
        if not remaining:
            return []
        for stream in streams.values():
            if not stream:
                continue
            index = stream[0]
            kind, _, _, value, *_ = events[index]
            if kind in TASK_EVENTS:
                if index != tasks[task]:
                    continue
            elif value != free:
                continue
            stream.pop(0)
            delta = {"reserve": -1, "rollback": 1, "retire": 1}.get(kind, 0)
            tail = merge(free + delta, remaining - 1, task + (kind in TASK_EVENTS))
            stream.insert(0, index)
            if tail is not None:
                return [events[index], *tail]
        return None

    path = merge(int(limit), len(events), 0)
    assert path is not None, log
    return limit, final, events, path


def masked(header, data):
    mask = bytes([37, 83, 91, 17])
    n = len(data)
    if header & 8:
        assert n <= 125
    if n < 126:
        prefix = bytes([header, 128 + n])
    elif n <= 65535:
        prefix = bytes([header, 254]) + n.to_bytes(2, "big")
    else:
        prefix = bytes([header, 255]) + n.to_bytes(8, "big")
    return prefix + mask + bytes(x ^ mask[i % 4] for i, x in enumerate(data))


def trace(
    binary,
    source,
    reuse=False,
    parallel=False,
    admission=None,
    storage=None,
    split=False,
    replacement=None,
    schedule=None,
):
    if replacement is not None:
        assert admission is not None and replacement in ("retired", "live")
        parallel = split = True
        # Both workers must reach accept through the normal poll and reservation.
        # Let the selected worker start the third task before its rival proceeds.
        accept = "int fd = accept(listener, NULL, NULL);"
        source = once(
            source,
            accept,
            f"""
      if (atomic_load(&serial) == 2) {{
        static _Atomic unsigned contenders;
        atomic_fetch_add(&contenders, 1);
        while (atomic_load(&contenders) < 2) {{}}
        if ((reactor.count != 0) != {int(replacement == "live")})
          while (atomic_load(&serial) == 2) {{}}
      }}
      """
            + accept,
        )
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
                if storage is not None:
                    if line[0] in ("allocate", "release"):
                        storage.append(line)
                        continue
                    if line[0] == "frame":
                        storage.append(["read", *line[1:10]])
                if admission is None:
                    return line
                admission.append(line)
                if line[0] in TASK_EVENTS:
                    return line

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

        def dispatch(actor, frame, header, data, *, reject=False):
            wire = masked(header, data)
            peers[actor].sendall(wire)
            row = sample(bindings[actor])
            if reject:
                assert read() == ["done", *bindings[actor]]
                assert read() == ["free", *bindings[actor][:3]]
            elif not (parallel and len(records) < 2):
                assert read() == ["park", *bindings[actor]]
            size = row[-1]
            assert size <= 1048576 + 10
            recipient = actor
            if storage is not None and (size or reject):
                live = [peer for peer in peers if peer.fileno() >= 0]
                (reader,) = select.select(live, [], [], 3)[0]
                recipient = peers.index(reader)
            if reject:
                # receive sends the close after readFrame returns. Read to EOF.
                with peers[recipient].makefile("rb") as response:
                    output = response.read()
                peers[actor].close()
            else:
                output = bytearray()
                while len(output) < size:
                    chunk = peers[recipient].recv(size - len(output))
                    assert chunk, "short frame"
                    output.extend(chunk)
            record = (
                actor,
                row[:9],
                frame,
                list(wire),
                list(output),
                row[9:12],
                row[12:15],
                list(data),
            )
            if storage is not None:
                record += (reject, recipient if output else None)
            records.append(record)

        try:
            steps = schedule or SCHEDULE
            for step in steps[:2]:
                admit()
                dispatch(*step)
            if parallel:
                # The first worker is paused inside the first task. A second
                # worker must have admitted the other peer before either resumes.
                assert bindings[0][1] != bindings[1][1]
                assert bindings[0][2] == bindings[1][2]
                assert server.stdin.write(b"xx") == 2
                assert sorted([read(), read()]) == [["park", *b] for b in bindings]
            if split:
                dispatch(0, "Continue", 0, b"\xf0\x9f")
                dispatch(1, "Continue", 0, b"!")
                dispatch(0, "Ping", 137, b"?")
                dispatch(0, "Continue", 0, b"\x8c\x8d\xe2")
                dispatch(1, "Finish", 128, b"b")
                dispatch(0, "Finish", 128, b"\x82\xac")
                dispatch(0, "StartText", 1, b"a\xf0")
                dispatch(1, "StartText", 1, b"bc\xe2" if parallel else b"b\xe2")
                dispatch(0, "Continue", 0, b"\x80", reject=True)
                if replacement is not None:
                    dispatch(1, "Continue", 0, b"\x82\xac")
                    before = len(admission)
                    admit()
                    reserved = [
                        row[1] for row in admission[before:] if row[0] == "reserve"
                    ]
                    assert sorted(reserved) == sorted(b[1] for b in bindings[:2])
                    if replacement == "retired":
                        assert bindings[2][1:3] == bindings[0][1:3]
                    else:
                        assert bindings[2][1] == bindings[1][1]
                        assert bindings[2][2] != bindings[1][2]
                    dispatch(1, "Continue", 0, b"!")
                    dispatch(2, "StartText", 1, b"new\xf0")
                    dispatch(1, "Ping", 137, b"?")
                    dispatch(2, "Continue", 0, b"\x9f\x8c")
                    dispatch(1, "Finish", 128, b"")
                    dispatch(2, "Finish", 128, b"\x8d!")
                    retire(2)
                    dispatch(1, "StartText", 1, b"b\xe2")
                dispatch(1, "Finish", 128, b"\x82", reject=True)
            elif storage is not None and schedule is None:
                admit()
                dispatch(2, "StartText", 1, bytes(range(125)))
                retire(1)
                admit()
                assert bindings[3][1:3] == bindings[1][1:3]
                dispatch(3, "StartBinary", 2, b"a")
                dispatch(2, "Ping", 137, bytes(range(255, 130, -1)))
                dispatch(3, "Finish", 128, b"bc")
                dispatch(3, "StartText", 1, b"n")
                dispatch(2, "Continue", 0, b"!")
                dispatch(3, "Ping", 137, b"?")
                dispatch(3, "Continue", 0, b"e")
                dispatch(3, "Finish", 128, b"w")
                dispatch(0, "Finish", 128, bytes(range(126)))
                dispatch(2, "Finish", 128, b"")
                retire(3)
                retire(0)
                retire(2)
            elif reuse:
                retire(0)
                admit()
                assert bindings[2][1:3] == bindings[0][1:3]
                dispatch(2, "StartBinary", 2, b"a")
                dispatch(1, "Ping", 137, b"?")
                dispatch(2, "Finish", 128, b"b")
                dispatch(1, "Finish", 128, b"b")
                retire(2)
                retire(1)
            else:
                for step in steps[2:]:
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


def sample_term(actor, place, frame, wire, out, entry, result, chunk, *, capture=None):
    def payload(field, data):
        if capture is None:
            return data
        path = capture.with_suffix("." + field)
        path.write_bytes(bytes(data))
        return f'(← readBytes "{path.name}")'

    return (
        f"⟨{actor}, {fields(place)}, .{frame}, {payload('input', wire)}, "
        f"{payload('output', out)}, {fields(entry)}, {fields(result)}, "
        f"{payload('chunk', chunk)}⟩"
    )


def samples(records):
    rows = ",\n".join(f"  {sample_term(*row)}" for row in records)
    return f"[\n{rows}]"


def witness(records, check="accepts"):
    a, b = [fields(row[1]) for row in records[:2]]
    return f"{check} {a} {b} {samples(records)}"


def recycled(records, check="reuse"):
    a, b, c = [fields(row[1]) for row in records[:3]]
    return f"{check} {a} {b} {c} {samples(records[:2])} {samples(records[2:])}"


def lean_event(row):
    kind, worker, slot, value, *extra = row
    if kind == "frame":
        return f".frame {fields([value, worker, slot, *extra])}"
    if kind in TASK_EVENTS:
        return f".{kind} ({worker}, {slot}) " + " ".join(map(str, [value, *extra]))
    if kind in ("retry", "retire"):
        (n,) = extra
        action = f"(.{kind} {n})"
    else:
        assert not extra
        action = "." + kind
    return f".count ⟨{action}, ({worker}, {slot}), {value}⟩"


def events(rows):
    return "[\n  " + ",\n  ".join(map(lean_event, rows)) + "]"


def history(name, run):
    limit, final, log, order = run
    return f"def {name} : History := ⟨nativeCode, {limit}, {final}, {events(log)}, {events(order)}⟩"


def mutations(parallel, reuse):
    changes, retried = parallel[-1], reuse[-1]
    rollback = next(i for i, e in enumerate(retried) if e[0] == "rollback")
    failed, rest = retried[: rollback + 1], retried[rollback + 1 :]
    # The first failed attempt holds no task and has zero net effect.
    # All five edits still satisfy both the counter and the slot machine.
    substituted = [(kind, w, slot + 1, *args) for kind, w, slot, *args in failed]
    foreign = [(kind, w + 1, slot, *args) for kind, w, slot, *args in failed]
    examples = []
    for order in [
        rest,
        failed + retried,
        rest + failed,
        substituted + rest,
        foreign + retried,
    ]:
        examples.append(f"""
example : let xs : List Event := {events(order)}
          balanced reuseRun.limit reuseRun.final (xs.filterMap Event.change) = true ∧
          lifetimes xs = true ∧ faithful reuseRun.log xs = false := by decide +kernel""")

    # Insert a spurious failure, or replace the losing worker's load and
    # failed attempts with a fresh load of the updated count.
    i = next(i for i, e in enumerate(changes) if e[0] == "retry" and e[3] != e[4])
    _, worker, slot, old, _ = changes[i]
    extra = changes[: i + 1] + [("retry", worker, slot, old, old)] + changes[i + 1 :]
    fresh = [e for e in changes[:i] if e[1] != worker]
    fresh += [("observe", worker, slot, old), *changes[i + 1 :]]
    for order in [extra, fresh]:
        examples.append(f"""
example : let xs : List Event := {events(order)}
          balanced dualRun.limit dualRun.final (xs.filterMap Event.change) = true ∧
          lifetimes xs = true ∧ faithful dualRun.log xs = false := by decide +kernel""")

    # Keep every counter value. Change only the return path or occupant,
    # or move a frame past the release of its slot.
    retired = next(i for i, e in enumerate(retried) if e[0] == "retire")
    wrong_path = retried.copy()
    wrong_path[rollback] = ("retire", *retried[rollback][1:], 0)
    wrong_id = retried.copy()
    wrong_id[retired] = (*retried[retired][:-1], 2)
    late_frame = retried.copy()
    assert late_frame[retired - 3][0] == "frame"
    late_frame.insert(retired, late_frame.pop(retired - 3))
    for order in [wrong_path, wrong_id, late_frame]:
        examples.append(f"""
example : let xs : List Event := {events(order)}
          balanced reuseRun.limit reuseRun.final (xs.filterMap Event.change) = true ∧
          lifetimes xs = false ∧ faithful reuseRun.log xs = false := by decide +kernel""")

    wrong_slot = retried.copy()
    wrong_slot[rollback] = ("rollback", 0, 0, retried[rollback][-1])
    for name, order in [
        ("dualRun", changes[:-1]),
        ("reuseRun", wrong_slot),
        ("reuseRun", retried[:rollback] + rest),
        ("dualRun", changes[:i] + changes[i + 1 :]),
    ]:
        examples.append(f"""
example : balanced {name}.limit {name}.final
    (({events(order)} : List Event).filterMap Event.change) = false := by decide +kernel""")
    return "\n".join(examples)


SKIP_ROLLBACK = (
    "if (free_slot->incoming.fd < 0)",
    "if (fd >= 0) if (free_slot->incoming.fd < 0)",
)


def compiled_mutations(source, compile_server):
    load = "atomic_load(&admission_slots)"
    relaxed = "atomic_load_explicit(&admission_slots, memory_order_relaxed)"
    cas = "atomic_compare_exchange_weak(&admission_slots, &available, available - 1)"
    explicit = "atomic_compare_exchange_weak_explicit(&admission_slots, &available, available - 1, "
    for original, replacement in [
        (
            "atomic_store(&admission_slots, slots)",
            "atomic_store_explicit(&admission_slots, slots, memory_order_release)",
        ),
        ("!retry_at && " + load, "!retry_at && " + relaxed),
        ("available = " + load, "available = " + relaxed),
        (cas, explicit + "memory_order_seq_cst, memory_order_relaxed)"),
        (cas, explicit + "memory_order_acq_rel, memory_order_acquire)"),
        (cas, cas.replace("available - 1", "available - 2")),
    ]:
        yield atomics(compile_server(once(source, original, replacement)))

    def reject(unit):
        ir = compile_server(unit)
        try:
            actual = atomics(ir)
        except ValueError:
            return
        raise AssertionError(f"accepted malformed admission code {actual}")

    store = "atomic_store(&admission_slots, slots)"
    reject(once(source, store, "atomic_store(&admission_slots, slots + 1)"))
    add = "atomic_fetch_add(&admission_slots, 1)"
    for marker in ["if (free_slot->incoming.fd < 0)", "s->mapping = NULL;"]:
        start = source.index(add, source.index(marker))
        before, after = source[:start], source[start + len(add) :]
        for replacement in [
            "atomic_fetch_add_explicit(&admission_slots, 1, memory_order_release)",
            "atomic_fetch_add(&admission_slots, 2)",
        ]:
            yield atomics(compile_server(before + replacement + after))
        reject(before + "(void)0" + after)

    # Keep both increment sites and their operands. Error-only changes can
    # preserve every response in a successful run.
    guard = "if (free_slot->incoming.fd < 0)"
    done = "if (s->done)"
    rollback = f"{guard}\n      {add};"
    retire = f"s->mapping = NULL;\n    {add};"
    for old, new in [
        SKIP_ROLLBACK,
        (guard, "if (tasks[0].incoming.fd < 0)"),
        (
            "if (s->mapping == MAP_FAILED)\n    return 0;",
            "if (s->mapping == MAP_FAILED) return 1;",
        ),
        (
            "munmap(s->mapping, s->length);\n    return 0;",
            "munmap(s->mapping, s->length); return 1;",
        ),
        ("close_stream(&free_slot->incoming);", "close(fd);"),
        (
            "prepare_task(free_slot, reactor.page)) {",
            "prepare_task(free_slot, reactor.page)) { free_slot->incoming.fd = -1;",
        ),
        (rollback, f"{guard} do {{ {add}; }} while (status);"),
        (done, "if (tasks[0].done)"),
        (done, "if (s->done && !reactor.status)"),
        (retire, f"s->mapping = NULL; do {{ {add}; }} while (reactor.status);"),
        (retire, f"s->mapping = NULL; if (!reactor.status) {add};"),
        (retire, f"{add}; s->mapping = NULL;"),
        ("s->mapping = NULL;", "tasks[0].mapping = NULL;"),
        (
            "if (munmap(s->mapping, s->length) || failed)",
            "if (munmap(tasks[0].mapping, s->length) || failed)",
        ),
        (done, "if (!s->done)"),
    ]:
        ir = compile_server(once(source, old, new))
        assert ir.count("@admission_slots") == 7, new
        assert ir.count("atomicrmw add ptr @admission_slots, i64 1 seq_cst") == 2, new
        try:
            mutant = atomics(ir)
        except ValueError:
            continue
        yield mutant


def check(work):
    raw = subprocess.check_output(
        [os.environ.get("ALUNAN", ROOT / "target/debug/alunan"), "dump-c", "--locked", "--bin", "server"],
        cwd=APP,
        text=True,
    )
    compile_server = partial(compile_ir, work, native_compiler())
    code = atomics(compile_server(raw))
    source = instrument(raw)
    single_log = []
    records = trace(work / "server", source, admission=single_log)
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
    # Force the same failed accept. The wire replies hide the lost reservation.
    missing_log = []
    missing = trace(
        work / "missing",
        once(source, *SKIP_ROLLBACK),
        reuse=True,
        admission=missing_log,
    )
    assert [r[4] for r in missing] == [r[4] for r in recycled_run]
    unbalanced = accounting(missing_log)
    assert int(unbalanced[0]) == int(unbalanced[1]) + 1
    # Rename one descriptor consistently across all model samples. Only
    # the independent task history can distinguish this from a valid run.
    fd = max(row[1][3] for row in records) + 1
    renamed = [
        (actor, [*place[:3], fd, *place[4:]] if actor == 0 else place, *rest)
        for actor, place, *rest in records
    ]
    single = accounting(single_log)
    parallel = accounting(parallel_log, parallel=True)
    reuse = accounting(reuse_log, failed=True)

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
    counterexamples = "\n".join(
        f"example : withCode {mutant} = false := by decide +kernel"
        for mutant in compiled_mutations(raw, compile_server)
    )
    (work / "Observed.lean").write_text(f"""import DispatchCapacity
open Dispatch Admission Scheduler
set_option maxHeartbeats 4000000
def nativeCode : Atomics := {code}

theorem nativeReturns {{limit old : Nat}} {{xs : List Event}} {{slot : Slot}}
    (prior : Steps nativeCode limit xs old) (id : Option Nat)
    (here : phaseAt xs slot = some (id.elim .reserved Phase.done)) :
    let ys := xs ++ returnEvents nativeCode.paths slot id old
    Steps nativeCode limit ys (↑old + 1) ∧ phaseAt ys slot = some .idle :=
  prior.afterReturn (by decide +kernel) id here

theorem nativeCapacity {{limit : Nat}} {{xs ys : List Event}} {{value : Int}}
    (fits : limit < 2 ^ 63) (steps : Steps nativeCode limit (xs ++ ys) value) :
    ∃ s, Admission.replay ⟨limit, [], []⟩ (xs.filterMap Event.change) = some s ∧
      s.valid limit ∧ Agreement xs s ∧ s.free < 2 ^ 63 ∧
      nativeCode.counter limit (xs.filterMap Event.change) = some s.free :=
  steps.capacity (by decide +kernel) fits

{history("singleRun", single)}
{history("dualRun", parallel)}
{history("reuseRun", reuse)}
{history("missingRollback", unbalanced)}
example : {recycled(missing, "recycle missingRollback")} = false := by decide +kernel

theorem observed : {witness(records, "pair singleRun")} = true := by decide +kernel
theorem execution : {witness(records, "Paired singleRun")} := pairRefines observed
def withCode (code : Atomics) := {witness(dual, "pair {dualRun with code := code}")}
theorem parallelRun : withCode nativeCode = true := by decide +kernel
theorem parallelExecution : {witness(dual, "Paired dualRun")} := pairRefines parallelRun
theorem replacementRun : {recycled(recycled_run, "recycle reuseRun")} = true := by decide +kernel
theorem continued : {recycled(recycled_run, "Recycled reuseRun")} := recycleRefines replacementRun

#print axioms Admission.counterAgrees
#print axioms Admission.prefixes
#print axioms Admission.restored
#print axioms Scheduler.preservesWorkers
#print axioms Scheduler.everySlot
#print axioms Scheduler.frameLive
#print axioms Scheduler.Steps.conserves
#print axioms nativeReturns
#print axioms Scheduler.Steps.capacity
#print axioms Scheduler.Steps.restored
#print axioms Scheduler.Steps.ofOrder
#print axioms nativeCapacity
#print axioms DispatchCapacity.saturated
#print axioms Scheduler.certified
#print axioms Scheduler.Certified.frameHeld
#print axioms execution
#print axioms parallelExecution
#print axioms continued

{counterexamples}
{mutations(parallel, reuse)}
example : {witness(renamed)} = true ∧
          {witness(renamed, "pair singleRun")} = false := by decide +kernel
example : {witness(merged)} = false := by decide +kernel
example : {recycled(leaked)} = false := by decide +kernel
example : {recycled(retired)} = false := by decide +kernel
example : {witness(alias)} = false := by decide +kernel
example : {witness(wrong)} = false := by decide +kernel
""")


def compile_models(work):
    packages = VERIFY / "protocol/.lake/packages"
    paths = [work, *(p / ".lake/build/lib/lean" for p in sorted(packages.iterdir()))]
    env = dict(os.environ, LEAN_PATH=os.pathsep.join(map(str, paths)))
    for path in [
        VERIFY / "AlunanFinite.lean",
        APP / "model/Fragments.lean",
        APP / "model/FragmentCases.lean",
        VERIFY / "Dispatch.lean",
        VERIFY / "Admission.lean",
        VERIFY / "Scheduler.lean",
        ROOT / "tests/DispatchCapacity.lean",
    ]:
        shutil.copy(path, work)
        subprocess.run(
            ["lean", "-o", path.stem + ".olean", path.name],
            cwd=work,
            env=env,
            check=True,
        )
    return env


def observations(work, env, name):
    result = subprocess.run(
        ["lean", name],
        cwd=work,
        env=env,
        text=True,
        stdout=subprocess.PIPE,
        check=False,
    )
    print(result.stdout)
    result.check_returncode()
    return result


def main(work):
    check(work)
    result = observations(work, compile_models(work), "Observed.lean")
    audits = re.findall(r"depends on axioms: \[(.*)\]", result.stdout)
    assert len(audits) == 18
    for axioms in audits:
        assert set(axioms.split(", ")) <= {"propext", "Classical.choice", "Quot.sound"}
    print(
        "Checked eight frames each on one and two workers, six across slot reuse. "
        "Proved capacity for finite worker interleavings under the native atomic and slot rules. "
        "Checked four-worker saturation and six counterexamples. "
        "Rejected a live rollback leak, 20 trace and 28 compiled admission mutations."
    )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(directory))
