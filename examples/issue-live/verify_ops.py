# /// script
# requires-python = ">=3.11"
# dependencies = ["websockets==17.4"]
# ///
"""Run uv run verify_ops.py /absolute/path/to/alunan."""

import asyncio
import json
import os
import subprocess
import sys
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory

from live import Subscribers

PACKAGE = Path(__file__).resolve().parent
TRACKER = PACKAGE.parent / "issues"
sys.path.insert(0, str(TRACKER))
from telemetry import Telemetry
from transport import ADAPTER, Config, launch
from verify import committed, edit, expect, issue, request, send
from verify_live import message, refused, subscribe


def check_snapshot(sink, events):
    expected = {
        "counts": dict(Counter(events)),
        "recent": [{"event": name} for name in events[-64:]],
    }
    if json.loads(json.dumps(sink.snapshot())) != expected:
        raise AssertionError("unexpected tracker counts or log fields")


def check_sink():
    class Label(str):
        pass

    sink = Telemetry()
    for invalid in (Label("sent"), b"sent", "http_202", "Bearer private", "failed: secret"):
        try:
            sink.record(invalid)
        except ValueError:
            continue
        raise AssertionError("accepted an invalid event")
    check_snapshot(sink, [])
    events = ["started"] + ["sent", "slow"] * 40 + ["stopped"]
    for name in events:
        sink.record(name)
    snapshot = sink.snapshot()
    snapshot["counts"].clear()
    snapshot["recent"][0].clear()
    check_snapshot(sink, events)


async def check_session(service, peers):
    reader, editor = service.reader, service.editor

    async def authorize(field):
        if not await service.authorize_live(field):
            raise PermissionError("private authorization failure")
        return True

    async with peers.listen(authorize) as (host, port):
        url = f"ws://{host}:{port}/events"
        await refused(url, b"Bearer " + b"!" * 24)
        async with subscribe(url, reader) as first, subscribe(url, editor) as second:
            original = issue(1, "private", opened=True)
            post = request(b"POST /issues", editor, "private")
            expect(await send(service, post), (201, original))
            expect(await send(service, request(b"GET /issues/1", reader)), (200, original))
            expect(await send(service, edit(None, "anonymous")), (401, b""))
            expect(await send(service, edit(reader, "forbidden")), (403, b""))
            expect(await send(service, edit(editor, "stale", 2)), (412, b""))
            body = issue(2, "revised", 1)
            expect(await send(service, edit(editor, "revised")), (200, body))
            await message(first, body)
            await message(second, body)


async def check_callback_failure(binary, directory):
    sink = Telemetry()
    failure = RuntimeError("private callback failure")

    def fail(body):
        raise failure

    try:
        async with launch(binary, directory, record=sink.record, on_edit=fail) as service:
            stream, writer = await asyncio.open_connection(*service.address)
            writer.write(edit(service.editor, "saved", 2))
            await writer.drain()
            expect(await stream.read(), b"")
            writer.close()
            await writer.wait_closed()
    except RuntimeError as error:
        if error is not failure:
            raise
    else:
        raise AssertionError("lost callback failure")
    check_snapshot(sink, ["started", "edited", "failed", "stopped"])
    committed(directory, (1, 3, "saved", 0), [(1, 2, "revised", 0, 1), (1, 3, "saved", 0, 2)])


async def verify(binary, directory):
    sink = Telemetry()
    try:
        async with launch(binary, directory, config={"max_peers": 1}, record=sink.record):
            raise AssertionError("accepted an untyped configuration")
    except TypeError:
        expect(directory.exists(), False)
        check_snapshot(sink, [])

    peers = Subscribers(record=sink.record)
    config = Config(max_peers=1, peer_seconds=2)
    async with launch(binary, directory, config=config, record=sink.record,
                      on_edit=peers.publish) as service:
        check_snapshot(sink, ["started"])
        await check_session(service, peers)

        pending, writer = await asyncio.open_connection(*service.address)
        writer.write(edit(service.editor, "partial", 2)[:-1])
        await writer.drain()
        busy, extra = await asyncio.open_connection(*service.address)
        expect(await asyncio.wait_for(busy.read(), 1), b"")
        extra.close()
        await extra.wait_closed()
        expect(pending.at_eof(), False)
        events = [
            "started", "denied", "subscribed", "subscribed", "http_201", "http_200",
            "http_401", "http_403", "http_412", "edited", "sent", "sent", "http_busy",
        ]
        check_snapshot(sink, events)

    expect(await asyncio.wait_for(pending.read(), 1), b"")
    writer.close()
    await writer.wait_closed()
    check_snapshot(sink, events + ["http_abandoned", "stopped"])
    committed(directory, (1, 2, "revised", 0), [(1, 2, "revised", 0, 1)])
    await check_callback_failure(binary, directory)


def main(compiler):
    check_sink()
    with TemporaryDirectory(dir=PACKAGE) as tmp:
        work = Path(tmp)
        binary = work / "issues"
        env = dict(os.environ, TMPDIR=tmp, CLANG_MODULE_CACHE_PATH=str(work / "modules"))
        subprocess.run([compiler, "build", "--locked", "-o", binary],
                       cwd=TRACKER, check=True, env=env)

        launches = []

        def check_grants(event, args):
            if event == "subprocess.Popen":
                executable, argv, _, grants = args
                launches.append(Path(executable) == binary and len(argv) == 1 and grants == {
                    "ALUNAN_TOOLS": "1",
                    "ALUNAN_TOOL_issue_store": str(ADAPTER),
                    "ALUNAN_ARGV_issue_store": "all",
                })

        sys.addaudithook(check_grants)
        asyncio.run(asyncio.wait_for(verify(binary, work / "private"), 60))
        expect(launches, [True, True])
    print("Tracker counts and recent events match HTTP replies, saved edits and live messages.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
