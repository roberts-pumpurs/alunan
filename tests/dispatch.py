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
        + marker
        + r"""
  fprintf(stderr, "start %d %d\n", index, tasks[index].incoming.fd);""",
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
        "sent[current_task - tasks] = 0;\n    "
        + call
        + rf"""
    {{
      Task *t = current_task;
      if (observed) abort();
      observed = t;
      if (resolve_stream({stream}) != &t->incoming || {array}.len != 1048576)
        abort();
      fprintf(stderr, "frame %td %d %zu %zu %zu %zu %zu %u %zu %zu\n",
              t - tasks, t->incoming.fd, (size_t)t->mapping, (size_t){array}.data,
              (size_t)t->task.base, (size_t)&{state}->f0,
              (size_t)t->mapping + t->length, (unsigned){state}->f0, {state}->f1, sent[t - tasks]);
    }}""",
    )
    source = once(
        source,
        "current_task = NULL;",
        r"""
      if (current_task != s) abort();
      if (observed) {
        if (observed != s) abort();
        fprintf(stderr, "%s %u %d\n", s->done ? "done" : "park", i, s->incoming.fd);
        observed = NULL;
      }
      current_task = NULL;""",
    )
    return once(
        source,
        "s->mapping = NULL;",
        r"""
        s->mapping = NULL;
        fprintf(stderr, "free %u\n", i);""",
    )


def masked(header, data):
    mask = bytes([37, 83, 91, 17])
    return (
        bytes([header, 128 + len(data)])
        + mask
        + bytes(x ^ y for x, y in zip(data, mask))
    )


def trace(binary, source):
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
            assert row[:3] == ["frame", *binding], row
            return list(map(int, row[1:]))

        try:
            peers, bindings, records = [], [], []
            for _ in range(2):
                peer = stack.enter_context(connect(server, (host, port)))
                peers.append(peer)
                peer.sendall(REQUEST)
                response = b""
                while not response.endswith(b"\r\n\r\n"):
                    chunk = peer.recv(256)
                    assert chunk
                    response += chunk
                assert response.startswith(b"HTTP/1.1 101 ")
                event, slot, fd = read()
                assert event == "start"
                bindings.append([slot, fd])
            for actor, frame, header, data in SCHEDULE:
                wire = masked(header, data)
                peers[actor].sendall(wire)
                *binding, active, used, size = sample(bindings[actor])
                assert read() == ["park", *bindings[actor]]
                assert size <= 125
                output = peers[actor].recv(size, socket.MSG_WAITALL) if size else b""
                records.append(
                    (actor, binding, frame, list(wire), list(output), active, used)
                )
            for peer, binding in zip(peers, bindings):
                peer.sendall(masked(136, b"\x03\xe8"))
                sample(binding)
                assert read() == ["done", *binding]
                assert read() == ["free", binding[0]]
                assert peer.recv(4, socket.MSG_WAITALL) == b"\x88\x02\x03\xe8"
                assert peer.recv(1) == b""
            server.terminate()
            assert server.wait(timeout=5) == 0
            return records
        finally:
            if server.poll() is None:
                server.kill()


def witness(records):
    def binding(values):
        return "⟨" + ", ".join(map(str, values)) + "⟩"

    a, b = [binding(row[1]) for row in records[:2]]
    rows = ",\n".join(
        f"  ⟨{i}, {binding(place)}, .{frame}, {wire}, {out}, {tag}, {used}⟩"
        for i, place, frame, wire, out, tag, used in records
    )
    return f"accepts {a} {b} [\n{rows}]"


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
    (work / "Observed.lean").write_text(f"""import Dispatch
open Dispatch
set_option maxHeartbeats 4000000
theorem observed : {witness(records)} = true := by decide +kernel
theorem execution : {witness(records).replace("accepts", "Verified")} := refines observed
#print axioms execution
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
    (axioms,) = re.findall(r"depends on axioms: \[(.*)\]", result.stdout)
    assert set(axioms.split(", ")) <= {"propext", "Classical.choice", "Quot.sound"}
    print(
        "Two suspended tasks, eight checked steps. Rejected shared bytes and a binary echo sent as text."
    )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(directory))
