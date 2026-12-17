"""Run python3 -B verify.py /absolute/path/to/alunan."""

import asyncio
import json
import os
import shlex
import sqlite3
import subprocess
import sys
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

from transport import ADAPTER, PEER_SECONDS, Config, launch

PACKAGE = Path(__file__).resolve().parent


def expect(actual, expected):
    if actual != expected:
        raise AssertionError((actual, expected))


def request(route, auth=None, title=None, extra=b""):
    data = route + b" HTTP/1.1\r\nHost: localhost\r\n" + extra
    if auth is not None:
        data += b"Authorization: " + auth + b"\r\n"
    if title is None:
        return data + b"\r\n"
    body = title.encode()
    opened = b"true" if route == b"POST /issues" else b"false"
    return (data + b"Issue-Open: " + opened + b"\r\nContent-Type: text/plain\r\n"
            b"Content-Length: " + str(len(body)).encode() + b"\r\n\r\n" + body)


def edit(auth, title, version=1):
    return request(b"PUT /issues/1", auth, title, f'If-Match: "{version}"\r\n'.encode())


def issue(version, title, event=None, *, opened=False):
    row = {"id": 1, "version": version, "title": title, "open": opened}
    if event is not None:
        row["eventId"] = event
    return json.dumps(row, ensure_ascii=False, separators=(",", ":")).encode()


async def receive(reader):
    raw = await asyncio.wait_for(reader.read(), 4)
    head, body = raw.split(b"\r\n\r\n", 1)
    status, *fields = head.split(b"\r\n")
    protocol, code, _ = status.split(b" ", 2)
    expect(protocol, b"HTTP/1.1")
    headers = [field.lower().split(b": ", 1) for field in fields]
    for key, value in ((b"connection", b"close"), (b"content-length", str(len(body)).encode())):
        expect([v for k, v in headers if k == key], [value])
    if code == b"401":
        expect([v for k, v in headers if k == b"www-authenticate"], [b"bearer"])
    return int(code), body


async def send(service, data):
    reader, writer = await asyncio.open_connection(*service.address)
    try:
        writer.write(data)
        return await receive(reader)
    finally:
        writer.close()
        await writer.wait_closed()


def committed(directory, row, events):
    with closing(sqlite3.connect(directory / "issues.sqlite3")) as db:
        expect(db.execute("SELECT id, version, title, open FROM issues").fetchall(), [row])
        expect(db.execute("SELECT issue_id, version, title, open, event_id "
                          "FROM events ORDER BY event_id").fetchall(), events)


async def check_launch(binary, work):
    shared = work / "shared"
    shared.mkdir()
    shared.chmod(0o755)
    link = work / "alias"
    link.symlink_to(work)
    for path in (shared, link):
        try:
            async with launch(binary, path):
                raise AssertionError("accepted an unsafe working directory")
        except PermissionError:
            pass

    directory = work / "denied"
    directory.mkdir(mode=0o700)
    tools = {"ALUNAN_TOOLS": "1"}
    for grants, greeting in (({}, b"issues/2\n"), (tools, b""), (tools, b"issues/1\n")):
        denied = await asyncio.to_thread(
            subprocess.run, [binary], cwd=directory, env=grants, input=greeting,
            capture_output=True, timeout=4, check=False,
        )
        expect((denied.returncode, len(denied.stdout), len(denied.stderr)), (2, 0, 0))
    for frame in (b"\x00\x00" + bytes(30), b"\x14\x01"):
        invalid = await asyncio.to_thread(
            subprocess.run, [binary], cwd=directory, env=tools, input=b"issues/2\n" + frame,
            capture_output=True, timeout=4, check=False,
        )
        expect((invalid.returncode, len(invalid.stdout), len(invalid.stderr)), (2, 62, 0))
    wrapper = work / "limited"
    for key in ("ALUNAN_TOOL_issue_store", "ALUNAN_ARGV_issue_store"):
        wrapper.write_text(f"#!/bin/sh\nunset {key}\nexec {shlex.quote(str(binary))}\n")
        wrapper.chmod(0o700)
        async with launch(wrapper, directory) as service:
            post = request(b"POST /issues", service.editor, "blocked")
            expect(await send(service, post), (503, b""))
    expect(list(directory.iterdir()), [])


async def check_limits(binary, work):
    expect(Config(), Config(32, 2))
    for field, excess in (("max_peers", 33), ("peer_seconds", 3)):
        for value in (True, False, 1.0, "1", 0, -1, excess):
            try:
                Config(**{field: value})
            except ValueError:
                continue
            raise AssertionError((field, value))

    records = []
    async with launch(binary, work / "limited-peers", config=Config(1, 1),
                      record=records.append) as service:
        stream, peer = await asyncio.open_connection(*service.address)
        with closing(peer):
            peer.write(b"GET /issues/")
            refused, extra = await asyncio.open_connection(*service.address)
            with closing(extra):
                expect(await asyncio.wait_for(refused.read(), 0.5), b"")
            expect(records, ["started", "http_busy"])
            expect(await asyncio.wait_for(stream.read(), 1.5), b"")
        expect(await send(service, request(b"GET /issues/1")), (401, b""))
    expect(records, ["started", "http_busy", "http_abandoned", "http_401", "stopped"])


async def check_live(service, get):
    reader, editor = service.reader, service.editor
    if "Bearer" in repr(service):
        raise AssertionError("service exposed a credential")
    invalid = reader[:7] + b"!" + reader[8:]
    for field in (b"", reader[:-1], editor + b" ", invalid):
        expect(await service.authorize_live(field), False)

    check = asyncio.create_task(service.authorize_live(reader))
    # Let the launcher submit the check, then cancel before the reply arrives.
    await asyncio.sleep(0)
    await asyncio.sleep(0)
    check.cancel()
    try:
        await check
    except asyncio.CancelledError:
        pass
    else:
        raise AssertionError("subscription check did not cancel")
    expect(await service.authorize_live(invalid), False)
    expect(await send(service, b"\x00\x00" + reader), (400, b""))
    replies = await asyncio.gather(
        service.authorize_live(reader), send(service, get),
        service.authorize_live(invalid), service.authorize_live(editor),
    )
    expect(replies, [True, (404, b""), False, True])


async def verify(binary, work):
    await check_launch(binary, work)
    await check_limits(binary, work)
    directory = work / "private"
    events = []
    title = 'Rīga "Save"\0🚀'
    original = issue(1, title, opened=True)
    async with launch(binary, directory, on_edit=events.append) as service:
        expect(service.address[0], "127.0.0.1")
        reader, editor = service.reader, service.editor
        get = request(b"GET /issues/1", reader)
        post = request(b"POST /issues", editor, title)
        stream, peer = await asyncio.open_connection(*service.address)
        peer.write(post[:-1])
        await check_live(service, get)
        peer.write(post[-1:])
        expect(await receive(stream), (201, original))
        peer.close()
        expect(await send(service, get), (200, original))

        for data, status in (
            (request(b"GET /issues/1"), 401),
            (edit(b"Bearer invalid", "denied"), 401),
            (edit(reader, "forbidden"), 403),
            (request(b"POST /issues", reader, "forbidden"), 403),
            (edit(b"", "empty"), 400),
            (edit(editor + b"\r\nauthorization: " + editor, "duplicate"), 400),
            (request(b"GET /issues/01", reader), 400),
            (request(b"PUT /issues/1", editor, "missing"), 400),
            (request(b"PUT /issues/1", editor, "invalid", b"If-Match: 1\r\n"), 400),
            (edit(editor, "stale", 2), 412),
        ):
            expect(await send(service, data), (status, b""))
        expect(await send(service, get), (200, original))
        expect(events, [])
        committed(directory, (1, 1, title, 1), [])

        with closing(sqlite3.connect(directory / "issues.sqlite3")) as db:
            db.execute("""
                CREATE TRIGGER reject_event BEFORE INSERT ON events
                BEGIN SELECT RAISE(ABORT, 'event rejected'); END
            """)
            expect(await send(service, edit(editor, "rollback")), (500, b""))
            db.execute("DROP TRIGGER reject_event")
        committed(directory, (1, 1, title, 1), [])
        expect(events, [])

        titles = ("left 🚀", "right 🐛")
        replies = await asyncio.gather(*(send(service, edit(editor, t)) for t in titles))
        index = 1 - replies.index((412, b""))
        winner = titles[index]
        edited = issue(2, winner, 1)
        expect(replies[index], (200, edited))
        expect(events, [edited])
        saved = (1, 2, winner, 0)
        history = [(*saved, 1)]
        committed(directory, saved, history)

    expect(await service.authorize_live(reader), False)
    records = []
    async with launch(binary, directory, on_edit=events.append, record=records.append) as service:
        expect(await service.authorize_live(reader), False)
        expect(await service.authorize_live(editor), False)
        expect(await service.authorize_live(service.reader), True)
        expect(await send(service, get), (401, b""))
        expect(await send(service, edit(editor, "expired", 2)), (401, b""))
        get = request(b"GET /issues/1", service.reader)
        stream, peer = await asyncio.open_connection(*service.address)
        peer.write(b"GET /issues/")
        expect(await send(service, get), (200, issue(2, winner)))
        await asyncio.sleep(PEER_SECONDS * 0.6)
        peer.write(b"1")
        expect(await asyncio.wait_for(stream.read(), PEER_SECONDS * 0.7), b"")
        peer.close()

        pending, peer = await asyncio.open_connection(*service.address)
        peer.write(edit(service.editor, "unfinished", 2)[:-1])
        expect(await send(service, get), (200, issue(2, winner)))
        expect(pending.at_eof(), False)
        shutdown = asyncio.get_running_loop().time()
    if asyncio.get_running_loop().time() - shutdown >= PEER_SECONDS / 2:
        raise AssertionError("shutdown waited for the pending peer")
    expect(await asyncio.wait_for(pending.read(), 1), b"")
    peer.close()
    expect(records, ["started", "http_401", "http_401", "http_200", "http_abandoned",
                     "http_200", "http_abandoned", "stopped"])
    committed(directory, saved, history)

    wrapper = work / "lose-reply"
    wrapper.write_text(
        "#!/bin/sh\nprintf x >> attempts\n"
        f'{shlex.quote(str(ADAPTER))} "$@" >/dev/null || exit $?\nexit 5\n'
    )
    wrapper.chmod(0o700)
    records = []
    async with launch(binary, directory, adapter=wrapper, on_edit=events.append,
                      record=records.append) as service:
        expect(await send(service, edit(service.editor, "lost", 2)), (500, b""))
    expect(records, ["started", "http_500", "stopped"])
    expect((directory / "attempts").read_bytes(), b"x")
    expect(events, [edited])
    lost = (1, 3, "lost", 0)
    history.append((*lost, 2))
    committed(directory, lost, history)

    delivered = asyncio.Queue()
    records = []
    async with launch(binary, directory, on_edit=delivered.put_nowait,
                      record=records.append) as service:
        title = "\0" * 1024
        _, peer = await asyncio.open_connection(*service.address)
        peer.write(edit(service.editor, title, 3))
        peer.close()
        await peer.wait_closed()
        expect(await asyncio.wait_for(delivered.get(), 4), issue(4, title, 3))
        get = request(b"GET /issues/1", service.reader)
        expect(await send(service, get), (200, issue(4, title)))
        expect(delivered.empty(), True)
    expect(records, ["started", "edited", "http_200", "stopped"])
    final = (1, 4, title, 0)
    committed(directory, final, history + [(*final, 3)])


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as tmp:
        work = Path(tmp)
        binary = work / "issues"
        env = dict(os.environ, TMPDIR=tmp, CLANG_MODULE_CACHE_PATH=str(work / "modules"))
        subprocess.run([compiler, "build", "--locked", "-o", binary],
                       cwd=PACKAGE, check=True, env=env)
        asyncio.run(asyncio.wait_for(verify(binary, work), 60))
    print("Loopback edits, live authorization, session restart, SQLite history and lost replies passed.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
