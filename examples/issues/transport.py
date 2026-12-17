"""One loopback listener and one private, long-lived Alunan process."""

import asyncio
import os
import stat
import struct
from collections.abc import Awaitable, Callable
from contextlib import asynccontextmanager
from dataclasses import dataclass, field
from pathlib import Path

ADAPTER = Path(__file__).resolve().parents[1] / "issue-storage/adapter.py"
MAX_REQUEST = 5120
MAX_PEERS = 32
PEER_SECONDS = 2


@dataclass(frozen=True)
class Service:
    address: tuple
    reader: bytes = field(repr=False)
    editor: bytes = field(repr=False)
    authorize_live: Callable[[bytes], Awaitable[bool]] = field(repr=False)


async def _exchange(child, data, on_edit, *, live):
    child.stdin.write(struct.pack(">H", 0 if live else len(data)) + data)
    await child.stdin.drain()
    read = child.stdout.readexactly
    tag = await read(1)
    if live:
        if tag not in (b"A", b"D"):
            raise ValueError("invalid subscription decision")
        return tag == b"A"
    if tag == b"M":
        return None
    if tag not in (b"R", b"E"):
        raise ValueError("invalid reply tag")
    head, size = struct.unpack(">HH", await read(4))
    if not 0 < head <= 256 or size > 6254:
        raise ValueError("invalid reply size")
    header = await read(head)
    body = await read(size)
    if tag == b"E" and on_edit is not None:
        on_edit(body)
    return header + body


@asynccontextmanager
async def launch(binary, directory, *, on_edit=None, adapter=ADAPTER):
    """Use a trusted private directory. The optional edit callback must not block."""
    directory = Path(directory)
    directory.mkdir(mode=0o700, exist_ok=True)
    info = directory.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
        raise PermissionError("issues needs a private directory")
    grants = {
        "ALUNAN_TOOLS": "1",
        "ALUNAN_TOOL_issue_store": str(Path(adapter).resolve()),
        "ALUNAN_ARGV_issue_store": "all",
    }
    child = await asyncio.create_subprocess_exec(
        Path(binary).resolve(), cwd=directory, env=grants,
        stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE,
        stderr=asyncio.subprocess.DEVNULL,
    )
    loop = asyncio.get_running_loop()
    pipe = asyncio.Lock()
    peers = {}
    checks = set()
    failure = None

    async def exchange(data, *, live):
        nonlocal failure
        try:
            return await asyncio.wait_for(_exchange(child, data, on_edit, live=live), 10)
        except Exception as error:  # noqa: BLE001 - Propagate callback failures through launch.
            failure = error
            server.close()
            return None

    async def check_live(field):
        async with pipe:
            if not server.is_serving():
                return False
            return await exchange(field, live=True) is True

    async def authorize_live(field: bytes) -> bool:
        if not isinstance(field, bytes) or len(field) != 31 or not server.is_serving():
            return False
        # A cancelled caller must leave the pipe locked until its reply is consumed.
        check = loop.create_task(check_live(field))
        checks.add(check)
        check.add_done_callback(checks.discard)
        return await asyncio.shield(check)

    async def serve(reader, writer, deadline):
        timer = loop.call_at(deadline, writer.close)
        prefix = b""
        try:
            while len(prefix) < MAX_REQUEST:
                chunk = await reader.read(MAX_REQUEST - len(prefix))
                if not chunk:
                    return
                prefix += chunk
                async with pipe:
                    if not server.is_serving() or writer.is_closing() or loop.time() >= deadline:
                        return
                    reply = await exchange(prefix, live=False)
                    if failure:
                        return
                if reply is not None:
                    writer.write(reply)
                    await writer.drain()
                    return
        except OSError:
            pass
        finally:
            timer.cancel()
            writer.close()
            del peers[writer]

    def accept(reader, writer):
        if len(peers) >= MAX_PEERS or not server.is_serving():
            writer.close()
            return
        peers[writer] = loop.create_task(serve(reader, writer, loop.time() + PEER_SECONDS))

    try:
        child.stdin.write(b"issues/2\n")
        await child.stdin.drain()
        roles = await asyncio.wait_for(child.stdout.readexactly(62), 10)
        server = await asyncio.start_server(
            accept, "127.0.0.1", 0, limit=MAX_REQUEST, backlog=MAX_PEERS,
            start_serving=False,
        )
        try:
            await server.start_serving()
            yield Service(server.sockets[0].getsockname(), roles[:31], roles[31:], authorize_live)
        finally:
            server.close()
            for writer in peers:
                writer.close()
            await asyncio.gather(*peers.values(), *checks)
            await server.wait_closed()
        if failure:
            raise failure
    finally:
        child.stdin.close()
        try:
            status = await asyncio.wait_for(child.wait(), 2)
        except asyncio.TimeoutError:
            child.kill()
            await child.wait()
            raise
    if status:
        raise ChildProcessError(f"issues exited with status {status}")
