# /// script
# requires-python = ">=3.11"
# dependencies = ["websockets==17.4"]
# ///
"""Run uv run verify_live.py /absolute/path/to/alunan."""

import asyncio
import logging
import os
import sqlite3
import subprocess
import sys
from contextlib import asynccontextmanager, closing
from pathlib import Path
from tempfile import TemporaryDirectory

from live import Subscribers
from websockets.asyncio.client import connect
from websockets.exceptions import InvalidStatus

PACKAGE = Path(__file__).resolve().parent
TRACKER = PACKAGE.parent / "issues"
sys.path.insert(0, str(TRACKER))
from transport import launch
from verify import committed, edit, expect, issue, request, send

CLIENT_LOG = logging.getLogger("issue-live.verify")
CLIENT_LOG.disabled = True


@asynccontextmanager
async def tracker(binary, directory):
    peers = Subscribers()
    async with (
        launch(binary, directory, on_edit=peers.publish) as service,
        peers.listen(service.authorize_live) as (host, port),
    ):
        expect(host, "127.0.0.1")
        yield service, f"ws://{host}:{port}/events"


def subscribe(url, *fields):
    headers = [("Authorization", field.decode("ascii")) for field in fields]
    return connect(url, additional_headers=headers, proxy=None, compression=None,
                   logger=CLIENT_LOG)


async def refused(url, *fields):
    try:
        async with subscribe(url, *fields):
            raise AssertionError("unauthorized subscription")
    except InvalidStatus as error:
        expect(error.response.status_code, 401)
        expect(error.response.headers["WWW-Authenticate"], "Bearer")


async def message(peer, body):
    text = await asyncio.wait_for(peer.recv(), 3)
    expect(text.encode("utf-8"), body)


async def verify(binary, directory):
    async with tracker(binary, directory) as (service, url):
        reader, editor = service.reader, service.editor
        await refused(url)
        await refused(url, b"Bearer " + b"x" * 24)
        await refused(url, reader, editor)

        async with subscribe(url, reader) as peer:
            create = request(b"POST /issues", editor, "first")
            expect(await send(service, create), (201, issue(1, "first", opened=True)))
            get = request(b"GET /issues/1", reader)
            expect(await send(service, get), (200, issue(1, "first", opened=True)))
            for data, status in (
                (request(b"GET /events", reader), 400),
                (edit(None, "anonymous"), 401),
                (edit(reader, "forbidden"), 403),
                (request(b"PUT /issues/1", editor, "missing version"), 400),
                (edit(editor, "bad version", "x"), 400),
                (request(b"PUT /issues/2", editor, "missing issue", b'If-Match: "1"\r\n'), 404),
                (edit(editor, "stale", 2), 412),
            ):
                expect(await send(service, data), (status, b""))

            with closing(sqlite3.connect(directory / "issues.sqlite3")) as db:
                db.execute("""
                    CREATE TRIGGER reject_event BEFORE INSERT ON events
                    BEGIN SELECT RAISE(ABORT, 'event rejected'); END
                """)
                expect(await send(service, edit(editor, "rollback")), (500, b""))
                db.execute("DROP TRIGGER reject_event")
            committed(directory, (1, 1, "first", 1), [])

            titles = ('"Rīga"\0', "🚀\n")
            replies = await asyncio.gather(*(send(service, edit(editor, t)) for t in titles))
            winner = 1 - replies.index((412, b""))
            status, body = replies[winner]
            expect((status, body), (200, issue(2, titles[winner], 1)))
            await message(peer, body)
            row = (1, 2, titles[winner], 0)
            history = [(*row, 1)]
            committed(directory, row, history)

            async with subscribe(url, editor) as late:
                title = "\0" * 1024
                status, body = await send(service, edit(editor, title, 2))
                expect((status, body), (200, issue(3, title, 2)))
                await message(peer, body)
                await message(late, body)
            history.append((1, 3, title, 0, 2))

            _, writer = await asyncio.open_connection(*service.address)
            writer.write(edit(editor, "disconnected", 3))
            writer.close()
            await writer.wait_closed()
            await message(peer, issue(4, "disconnected", 3))
            history.append((1, 4, "disconnected", 0, 3))

    async with tracker(binary, directory) as (service, url):
        await refused(url, reader)
        await refused(url, editor)
        committed(directory, history[-1][:-1], history)
        paused = await subscribe(url, service.reader)
        paused.transport.pause_reading()
        async with subscribe(url, service.reader) as peer:
            status, body = await send(service, edit(service.editor, "restart", 4))
            expect((status, body), (200, issue(5, "restart", 4)))
            await message(peer, body)
            try:
                await asyncio.wait_for(peer.recv(), 0.2)
            except TimeoutError:
                pass
            else:
                raise AssertionError("duplicate event")
    paused.transport.resume_reading()
    await asyncio.wait_for(paused.wait_closed(), 2)
    history.append((1, 5, "restart", 0, 4))
    committed(directory, history[-1][:-1], history)


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as tmp:
        work = Path(tmp)
        binary = work / "issues"
        env = dict(os.environ, TMPDIR=tmp, CLANG_MODULE_CACHE_PATH=str(work / "modules"))
        subprocess.run([compiler, "build", "--locked", "-o", binary],
                       cwd=TRACKER, check=True, env=env)
        asyncio.run(asyncio.wait_for(verify(binary, work / "private"), 60))
    print("WebSocket messages match HTTP edits and saved events across a race and restart.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
