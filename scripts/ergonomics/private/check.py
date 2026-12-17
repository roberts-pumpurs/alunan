"""Run one private Wave 8 check against an absolute executable path."""

import os
import select
import signal
import socket
import subprocess
import sys
import time
from contextlib import ExitStack, contextmanager, suppress
from pathlib import Path
from tempfile import TemporaryDirectory


class Failure(Exception):
    pass


class Deadline(Exception):
    pass


def expire(signum, frame):
    raise Deadline("deadline exceeded")


def require(condition, reason):
    if not condition:
        raise Failure(reason)


@contextmanager
def program(exe, case, *args, files=None, unreadable=None, dirs=(), grants=None, seconds=4):
    with TemporaryDirectory(dir=os.getenv("TMPDIR")) as work:
        root = Path(work).resolve()
        for name, data in (files or {}).items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
            if name == unreadable:
                path.chmod(0)
                if os.access(path, os.R_OK):
                    raise RuntimeError("unreadable file requires an unprivileged user")

        env = {k: os.environ[k] for k in ("PATH", "TMPDIR", "HOME") if k in os.environ}
        env.update({f"ALUNAN_DIR_{name}": f"managed:{root}" for name in dirs})
        env.update(grants or {})
        child = subprocess.Popen(
            [exe, *args], cwd=root, env=env, start_new_session=True,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        )
        try:
            signal.setitimer(signal.ITIMER_REAL, seconds)
            yield child, root
        except Deadline as error:
            raise Deadline(f"{case}: {error}") from error
        except (Failure, ConnectionError) as error:
            raise Failure(f"{case}: {error}") from error
        finally:
            signal.setitimer(signal.ITIMER_REAL, 0)
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            except PermissionError:
                # macOS can return EPERM for an exited, unreaped process.
                if child.poll() is None:
                    raise
            child.wait()
            child.stdout.close()
            with suppress(BrokenPipeError):
                child.stdin.close()


def send(child, data):
    child.stdin.write(data)
    child.stdin.flush()


def expect(child, data, reason="stdout mismatch"):
    require(child.stdout.read(len(data)) == data, reason)


def finish(child, output=b"", status=0):
    child.stdin.close()
    expect(child, output)
    require(not child.stdout.read(1), "unexpected stdout")
    require(child.wait() == status, f"exit {child.returncode}, expected {status}")


def batch(exe, case, data, output=b"", status=0):
    with program(exe, case) as (child, _):
        send(child, data)
        finish(child, output, status)


def search(exe):
    dirs = ("READ_SearchRoot", "LIST", "INSPECT", "DESCEND")
    tree = {
        "z": b"last crow",
        "a/deep/sub/page": b"\ncrowcrow\n" + b"-\n" * 7 + b"crowbar\n",
        "a/skip/more": b"crow rare\n",
        "skip/first": b"crow rare\n",
        "skipper/skip": b"Crow\na crow: here\n",
        "a.txt": b"crow\n",
        "empty": b"",
    }
    with program(exe, "recursive matches", "crow", files=tree, dirs=dirs) as (child, _):
        finish(child, b"a.txt:1:crow\na/deep/sub/page:2:crowcrow\n"
                      b"a/deep/sub/page:10:crowbar\nskipper/skip:2:a crow: here\nz:1:last crow\n")
    with program(exe, "absent", "rare", files=tree, dirs=dirs) as (child, _):
        finish(child, status=1)
    tree["locked"] = b"private\n"
    with program(exe, "unreadable", "crow", files=tree, unreadable="locked", dirs=dirs) as (child, _):
        finish(child, status=2)


def fold(exe):
    batch(exe, "empty", b"")
    batch(exe, "duplicate keys", b"z 65535\naa 2\na 0\nz 65535\naa 11\nz 7\n",
          b"a 0\naa 13\nz 131077\n")
    batch(exe, "many keys", b"".join(bytes([key]) + b" 1\n" for key in range(122, 96, -1)),
          b"".join(bytes([key]) + b" 1\n" for key in range(97, 123)))


def decode(exe):
    with program(exe, "split records") as (child, _):
        for payload in (b"\x00\n\xffabc", b"", bytes(range(256)) * 4):
            frame = len(payload).to_bytes(2, "big") + payload
            send(child, frame[:1])
            time.sleep(0.03)
            send(child, frame[1:4])
            if frame[4:]:
                time.sleep(0.03)
                send(child, frame[4:])
            expect(child, payload + b"\n", "incomplete record output")
        finish(child)
    prefix = b"\x00\x01x\x00\x02yz"
    batch(exe, "truncated header", prefix + b"\x01", b"x\nyz\n", 2)
    batch(exe, "truncated body", prefix + b"\x00\x04hi", b"x\nyz\n", 2)
    batch(exe, "empty stream", b"")


def transform(exe):
    batch(exe, "empty array", b"[]", b"id,title\n")
    batch(exe, "plain title", b'[{"id":17,"title":"hello"}]', b'id,title\n17,"hello"\n')
    batch(exe, "quoted CSV",
          br'[{"title":"say \"x\",\nnow\\","extra":"y","id":65535}, {"id": 0, "title":""}]',
          b'id,title\n65535,"say ""x"",\nnow\\"\n0,""\n')
    for case, invalid in (
        ("missing title", b'{"id":42}'),
        ("missing id", b'{"title":"here"}'),
        ("string id", b'{"id":"7","title":"here"}'),
        ("boolean id", b'{"id":true,"title":"here"}'),
        ("large id", b'{"id":65536,"title":"here"}'),
        ("negative id", b'{"id":-1,"title":"here"}'),
        ("numeric title", b'{"id":42,"title":9}'),
    ):
        batch(exe, case, b'[{"id":5,"title":"ok"},' + invalid + b']', status=2)


def recover(exe):
    batch(exe, "empty log", b"")
    batch(exe, "no commit", b"put one red\n")
    log = (b"put zoo fox\nput cat sun\ndel absent\nput dog bird\ncommit\n"
           b"del dog\nput cat moon\nput cat sky\nput ant hill\ncommit\n")
    saved = b"ant hill\ncat sky\nzoo fox\n"
    batch(exe, "last write", log, saved)
    tail = b"del zoo\nput cat zero\nput bee hive\n"
    for cut in range(7):
        batch(exe, f"commit cut {cut}", log + tail + b"commit\n"[:cut], saved)
    batch(exe, "complete commit", log + tail + b"commit\n", b"ant hill\nbee hive\ncat zero\n")


def edit(exe):
    before = b"99 oldtitle\n"
    after = b"100 new\n"
    for request, status in ((b"allow 99 new\n", 0), (b"deny 99 new\n", 3),
                            (b"allow 98 new\n", 2), (b"allow 100 new\n", 2)):
        with program(exe, request.decode().strip(), files={"issue": before},
                     dirs=("READ_Store", "CREATE", "RENAME", "SYNC")) as (child, root):
            send(child, request)
            child.stdin.close()
            if not status:
                expect(child, after[:1], "missing notification")
                check_issue(root, after)
                expect(child, after[1:], "notification mismatch")
            finish(child, status=status)
            check_issue(root, before if status else after)


def check_issue(root, expected):
    issue = root / "issue"
    require(issue.is_file() and not issue.is_symlink(), "missing issue file")
    try:
        with issue.open("rb") as saved:
            require(saved.read(len(expected) + 1) == expected, "saved issue mismatch")
    except OSError as error:
        raise Failure("cannot read saved issue") from error


def leases(exe):
    for replies, output, status in ((b"++", b"!ba", 0), (b"-", b"", 2), (b"+-", b"a", 2)):
        with program(exe, f"leases {replies.decode()}") as (child, _):
            for lease, reply in zip(b"AB", replies):
                require(child.stdout.read1(2) == bytes([lease]), "wrong acquisition")
                send(child, bytes([reply]))
            finish(child, output, status)


def listener():
    return socket.create_server(("127.0.0.1", 0), backlog=8)


def address(server):
    return "127.0.0.1:%d" % server.getsockname()[1]


def client(exe, case, server):
    addr = address(server)
    return program(exe, case, addr, grants={
        "ALUNAN_CONNECT": addr, "ALUNAN_RESOLVE": addr, "ALUNAN_THREADS": "all",
    })


def readable(stream, delay=0):
    return bool(select.select([stream], [], [], delay)[0])


def accept(server, child):
    while not readable(server, 0.05):
        require(child.poll() is None, "exited before connection")
    return server.accept()[0]


def job(peer):
    name = peer.recv(2, socket.MSG_WAITALL)
    require(name in (b"a\n", b"b\n", b"c\n"), "invalid job request")
    return name[:1].decode()


def reply(peer, ok):
    peer.sendall(b"ok\n" if ok else b"fail\n")
    peer.shutdown(socket.SHUT_WR)


def refuse_connections(child, server, reason):
    while child.poll() is None:
        require(not readable(server, 0.02), reason)
    require(not readable(server), reason)
    finish(child, status=2)


def schedule(exe):
    for failed in ("none", "a", "b", "c"):
        case = "all jobs" if failed == "none" else f"failed job {failed}"
        with listener() as server, client(exe, case, server) as (child, _), ExitStack() as peers:
            child.stdin.close()
            jobs = {}
            for _ in range(2):
                peer = peers.enter_context(accept(server, child))
                name = job(peer)
                require(name in ("a", "b") and name not in jobs, "expected separate prerequisites")
                jobs[name] = peer
            first, second = ("b", "a") if failed == "a" else ("a", "b")
            require(not readable(server, 0.05), "job launched before replies")
            reply(jobs[first], True)
            require(not readable(server, 0.1), "job launched after one reply")
            reply(jobs[second], failed != second)
            if failed in ("none", "c"):
                peer = peers.enter_context(accept(server, child))
                require(job(peer) == "c", "expected dependent job")
                jobs["c"] = peer
                reply(peer, failed != "c")
            if failed == "none":
                finish(child, b"ok\n")
                require(not readable(server), "unexpected job connection")
            else:
                refuse_connections(child, server, "unexpected job connection")
            for peer in jobs.values():
                require(not peer.recv(1), "multiple requests on one connection")


def get_request(peer, addr):
    request = bytearray()
    while not request.endswith(b"\r\n\r\n"):
        byte = peer.recv(1)
        require(byte and len(request) < 16384, "incomplete or oversized request")
        request.extend(byte)
    lines = bytes(request).split(b"\r\n")
    require(lines[0] == b"GET / HTTP/1.1", "expected GET / HTTP/1.1")
    hosts = [line[5:].strip() for line in lines if line.lower().startswith(b"host:")]
    require(hosts == [addr.encode()], "wrong Host header")


def fetch(exe):
    for case in ("stream", "redirect", "stall"):
        with listener() as server, listener() as other, client(exe, case, server) as (child, _):
            child.stdin.close()
            with accept(server, child) as peer:
                get_request(peer, address(server))
                if case == "stream":
                    first = b"\x00\xffhead\n"
                    last = bytes(range(256)) * 8
                    length = str(len(first) + len(last)).encode()
                    peer.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: " + length +
                                 b"\r\n\r\n" + first)
                    expect(child, first, "first body chunk mismatch")
                    peer.sendall(last)
                    finish(child, last)
                elif case == "redirect":
                    peer.sendall(b"HTTP/1.1 302 Found\r\nLocation: http://" +
                                 address(other).encode() + b"/next\r\nContent-Length: 0\r\n\r\n")
                    peer.shutdown(socket.SHUT_WR)
                    refuse_connections(child, other, "connected to redirect origin")
                else:
                    signal.setitimer(signal.ITIMER_REAL, 3)
                    finish(child, status=2)
            require(not readable(server), "unexpected HTTP connection")


def connect(child, addr, slow):
    while True:
        peer = socket.socket()
        if slow:
            peer.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 32768)
        try:
            peer.connect(addr)
            return peer
        except ConnectionRefusedError:
            peer.close()
            require(child.poll() is None, "exited before listening")
            time.sleep(0.01)


def receive(peer, remaining):
    data = peer.recv(min(65536, len(remaining)))
    require(data and remaining[:len(data)] == data, "broadcast payload mismatch")
    return remaining[len(data):]


def broadcast(exe):
    large = memoryview(bytes(range(251)) * 33001 + b"\xff\x00end")
    for slow, payload in ((0, large), (1, large), (0, large[-5:])):
        with listener() as reserved:
            addr = reserved.getsockname()
            grants = {"ALUNAN_LISTEN": address(reserved), "ALUNAN_THREADS": "all"}
        case = f"slow client {slow + 1}, {len(payload)} bytes"
        with program(exe, case, grants["ALUNAN_LISTEN"], grants=grants,
                     seconds=15) as (child, _), ExitStack() as clients:
            peers = []
            for index in (0, 1):
                peer = clients.enter_context(connect(child, addr, index == slow))
                require(peer.recv(1) == b"+", "missing acceptance byte")
                peers.append(peer)
            fast = peers[1 - slow]
            pending = payload
            remaining = payload
            os.set_blocking(child.stdin.fileno(), False)
            while pending:
                reads, writes, _ = select.select([fast] if remaining else [], [child.stdin], [])
                if writes:
                    sent = os.write(child.stdin.fileno(), pending[:65536])
                    pending = pending[sent:]
                if reads:
                    remaining = receive(fast, remaining)
            child.stdin.close()
            while remaining:
                remaining = receive(fast, remaining)
            remaining = payload
            while remaining:
                remaining = receive(peers[slow], remaining)
            for peer in peers:
                require(not peer.recv(1), "extra broadcast bytes")
            finish(child)


TASKS = {
    "01": search, "02": fold, "03": decode, "04": transform, "05": schedule,
    "06": fetch, "07": recover, "08": broadcast, "09": edit, "10": leases,
}


def main(args):
    if len(args) != 2 or args[0] not in TASKS or not os.path.isabs(args[1]):
        print("usage: check.py TASK ABSOLUTE_EXECUTABLE")
        return 3
    task, exe = args
    signal.signal(signal.SIGALRM, expire)
    signal.signal(signal.SIGTERM, expire)
    try:
        TASKS[task](exe)
    except Failure as error:
        print(task, "failed", error)
        return 1
    except Deadline as error:
        print(task, "timeout", error)
        return 2
    except (OSError, RuntimeError) as error:
        print(task, "infrastructure", error)
        return 3
    print(task, "passed")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
