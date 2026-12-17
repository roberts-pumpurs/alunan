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
    source = once(source, count, count + " return 1;")
    marker = "static void start_connection(int index) {"
    source = once(
        source,
        marker,
        "static _Thread_local Task *observed;\nstatic _Thread_local size_t sent[MAX_STREAMS];\n"
        + "static _Thread_local unsigned serial, observed_id[MAX_STREAMS];\n"
        + marker
        + r"""
  observed_id[index] = serial++;
  fprintf(stderr, "start %u %d %d\n", observed_id[index], index, tasks[index].incoming.fd);""",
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
      fprintf(stderr, "frame %u %td %d %zu %zu %zu %zu %zu %u %zu %zu %u %zu %zu %zu\n",
              observed_id[t - tasks], t - tasks, t->incoming.fd, (size_t)t->mapping, (size_t){array}.data,
              (size_t)t->task.base, (size_t)&{state}->f0,
              (size_t)t->mapping + t->length, active, used, validated,
              (unsigned){state}->f0, {state}->f1, {state}->f2, sent[t - tasks]);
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
        fprintf(stderr, "%s %u %u %d\n", s->done ? "done" : "park", observed_id[i], i, s->incoming.fd);
        observed = NULL;
      }
      current_task = NULL;""",
    )
    return once(
        source,
        "s->mapping = NULL;",
        r"""
        s->mapping = NULL;
        fprintf(stderr, "free %u %u\n", observed_id[i], i);""",
    )


def masked(header, data):
    mask = bytes([37, 83, 91, 17])
    return (
        bytes([header, 128 + len(data)])
        + mask
        + bytes(x ^ y for x, y in zip(data, mask))
    )


def trace(binary, source, reuse=False):
    subprocess.run(
        ["cc", "-std=c11", "-O1", "-x", "c", "-", "-o", binary],
        input=source,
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
            [binary], env=env, stderr=subprocess.PIPE, bufsize=0
        ) as server,
        ExitStack() as stack,
    ):

        def read():
            assert select.select([server.stderr], [], [], 5)[0], "no dispatch"
            line = server.stderr.readline().decode().strip()
            assert line, server.poll()
            return line.split()

        def sample(binding):
            row = read()
            assert row[:4] == ["frame", *binding], row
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
            event, actor, slot, fd = read()
            assert event == "start" and int(actor) == len(bindings)
            bindings.append([actor, slot, fd])

        def retire(actor):
            peer, binding = peers[actor], bindings[actor]
            peer.sendall(masked(136, b"\x03\xe8"))
            sample(binding)
            assert read() == ["done", *binding]
            assert read() == ["free", *binding[:2]]
            assert peer.recv(4, socket.MSG_WAITALL) == b"\x88\x02\x03\xe8"
            assert peer.recv(1) == b""
            peer.close()

        def dispatch(actor, frame, header, data):
            wire = masked(header, data)
            peers[actor].sendall(wire)
            row = sample(bindings[actor])
            assert read() == ["park", *bindings[actor]]
            size = row[-1]
            assert size <= 125
            output = peers[actor].recv(size, socket.MSG_WAITALL) if size else b""
            records.append(
                (actor, row[:8], frame, list(wire), list(output), row[8:11], row[11:14])
            )

        try:
            admit()
            admit()
            for step in SCHEDULE[:2]:
                dispatch(*step)
            if reuse:
                retire(0)
                admit()
                assert bindings[2][1] == bindings[0][1]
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
    recycled_run = trace(work / "reuse", source, reuse=True)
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
open Dispatch
set_option maxHeartbeats 4000000
theorem observed : {witness(records)} = true := by decide +kernel
theorem execution : {witness(records).replace("accepts", "Verified")} := refines observed
#print axioms execution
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
    assert len(audits) == 2
    for axioms in audits:
        assert set(axioms.split(", ")) <= {"propext", "Classical.choice", "Quot.sound"}
    print(
        "Checked eight interleaved frames and six across slot reuse. Rejected four mutations."
    )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(directory))
