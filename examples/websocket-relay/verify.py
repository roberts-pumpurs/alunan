# /// script
# requires-python = ">=3.11"
# dependencies = ["websockets==17.4"]
# ///
"""Exercise a single Alunan dispatcher between independent WebSocket peers."""

import asyncio
import os
import socket
import subprocess
import sys
from contextlib import AsyncExitStack, asynccontextmanager
from pathlib import Path

from websockets.asyncio.client import connect
from websockets.asyncio.server import serve

HOST = "127.0.0.1"
BASE = {k: v for k, v in os.environ.items()
        if not k.startswith("ALUNAN_") and k != "FAIL_UPSTREAM_CLOSE"}


def sockets(pid):
    if sys.platform == "linux":
        return sum(path.is_socket() for path in Path(f"/proc/{pid}/fd").iterdir())
    listing = subprocess.check_output(
        ["lsof", "-a", "-nP", "-p", str(pid), "-iTCP", "-Ff"], text=True
    )
    return sum(line.startswith("f") for line in listing.splitlines())


def free_port(family, host):
    with socket.socket(family) as sock:
        sock.bind((host, 0))
        return sock.getsockname()[1]


@asynccontextmanager
async def listening(program, host, file_limit=None, **grants):
    family = socket.AF_INET6 if host == "::1" else socket.AF_INET
    port = free_port(family, host)
    endpoint = f"[{host}]:{port}" if family == socket.AF_INET6 else f"{host}:{port}"
    env = dict(BASE, ALUNAN_LISTEN=endpoint, **grants)
    command = [program]
    if file_limit:
        command = [sys.executable, "-c", """
import os, resource, sys
limit = int(sys.argv[1])
resource.setrlimit(resource.RLIMIT_NOFILE, (limit, limit))
os.execv(sys.argv[2], sys.argv[2:])
""", str(file_limit), program]
    proc = await asyncio.create_subprocess_exec(*command, env=env)
    try:
        for _ in range(100):
            try:
                async with connect(f"ws://{endpoint}/", proxy=None):
                    break
            except ConnectionRefusedError:
                assert proc.returncode is None, proc.returncode
                await asyncio.sleep(0.03)
        else:
            raise TimeoutError(f"{program} startup")
        yield proc, endpoint
        if proc.returncode is None:
            proc.terminate()
        assert await asyncio.wait_for(proc.wait(), 4) == 0
    finally:
        if proc.returncode is None:
            proc.kill()
            await proc.wait()
    with socket.socket(family) as probe:
        probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        probe.bind((host, port))


async def outbound_capacity(program):
    arrivals = asyncio.Queue()
    release = asyncio.Event()

    async def upstream(peer):
        data = await peer.recv()
        arrivals.put_nowait(data)
        await release.wait()
        await peer.send(data)
        await peer.wait_closed()

    async with serve(upstream, HOST, 0, compression=None) as server:
        address = f"{HOST}:{server.sockets[0].getsockname()[1]}"
        async with listening(program, HOST, file_limit=14, ALUNAN_CONNECT=address) as (proc, endpoint):
            uri = f"ws://{endpoint}/"
            async with AsyncExitStack() as stack:
                peers = [await stack.enter_async_context(connect(uri, proxy=None))]
                # The Linux translator inherits extra descriptors across exec.
                limit = 5
                if sys.platform == "linux":
                    used = len(list(Path(f"/proc/{proc.pid}/fd").iterdir()))
                    limit = (14 - used + 1) // 2
                assert 2 <= limit <= 5, limit
                for _ in range(limit - 1):
                    peers.append(await stack.enter_async_context(connect(uri, proxy=None)))
                queued = asyncio.ensure_future(connect(uri, proxy=None))
                try:
                    await asyncio.wait({queued}, timeout=.25)
                    assert not queued.done(), "admission took an upstream descriptor"
                    for i, peer in enumerate(peers):
                        await peer.send(str(i))
                        assert await arrivals.get() == str(i)
                    assert await asyncio.to_thread(sockets, proc.pid) == 2 * limit + 1
                    release.set()
                    for i, peer in enumerate(peers):
                        assert await peer.recv() == str(i)
                    await peers[-1].close()
                    admitted = await queued
                    await admitted.close()
                    assert admitted.close_code == 1000
                finally:
                    release.set()
                    queued.cancel()
                    await asyncio.gather(queued, return_exceptions=True)
    print(f"{limit} downstream peers kept capacity for all upstream connections", flush=True)


async def partial_write(program):
    finished = asyncio.Queue()

    async def upstream(peer):
        assert await peer.recv() == "x"
        await peer.send("partial reply")
        await peer.wait_closed()
        finished.put_nowait(peer.close_code)

    async with serve(upstream, HOST, 0, compression=None) as server:
        address = f"{HOST}:{server.sockets[0].getsockname()[1]}"
        for faults in [{}, {"FAIL_UPSTREAM_CLOSE": "1"}]:
            async with listening(program, HOST, ALUNAN_CONNECT=address, **faults) as (proc, endpoint):
                reader, writer = await asyncio.open_connection(HOST, int(endpoint.split(":")[1]))
                try:
                    writer.write(b"GET / HTTP/1.1\r\nHost: relay\r\nConnection: Upgrade\r\n"
                                 b"Upgrade: websocket\r\nSec-WebSocket-Version: 13\r\n"
                                 b"Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n")
                    assert (await reader.readuntil(b"\r\n\r\n")).startswith(b"HTTP/1.1 101 ")
                    writer.write(b"\x81\x81\x01\x02\x03\x04y")
                    # Including even one close byte would corrupt the partial reply.
                    data = await reader.read()
                    assert data == b"\x81\x0dpa", data
                    assert await finished.get() == 1006
                    assert await asyncio.to_thread(sockets, proc.pid) == 1
                finally:
                    writer.close()
                    await writer.wait_closed()
    print("downstream stopped at two payload bytes with and without upstream close failure")


async def exercise(program):
    pending = {}
    finished = asyncio.Queue()
    requests = asyncio.Queue()
    resume = asyncio.Event()

    async def upstream(peer):
        assert peer.request.path == "/relay"
        data = await peer.recv()
        pong = await peer.ping(b"upstream")
        await asyncio.wait_for(pong, 3)
        requests.put_nowait(data)
        if data == "no reply":
            await peer.close()
        elif data == "late reply":
            # Keep the socket active without completing the reply.
            for _ in range(2):
                await asyncio.sleep(12)
                pong = await peer.ping(b"still waiting")
                await asyncio.wait_for(pong, 3)
            await peer.wait_closed()
        elif data == "late close":
            # Leave the relay's close unread while fresh frames keep arriving.
            peer.transport.pause_reading()
            try:
                await peer.send("delivered")
                for _ in range(5):
                    await asyncio.sleep(0.4)
                    await peer.pong(b"late")
                await resume.wait()
            finally:
                peer.transport.resume_reading()
            await peer.wait_closed()
        elif data == "shutdown":
            await peer.wait_closed()
        else:
            if data in pending:
                await asyncio.wait_for(pending[data].wait(), 20)
            reply = data[::-1]
            await peer.send([reply[:1], reply[1:]])
            await peer.wait_closed()
        finished.put_nowait((data, peer.close_code))

    async with serve(upstream, HOST, 0, compression=None) as server:
        upstream_port = server.sockets[0].getsockname()[1]
        env = dict(
            BASE,
            ALUNAN_LISTEN=f"{HOST}:{free_port(socket.AF_INET, HOST)}",
            ALUNAN_CONNECT=f"{HOST}:{upstream_port}",
        )
        for missing in ("ALUNAN_LISTEN", "ALUNAN_CONNECT"):
            denied = await asyncio.create_subprocess_exec(
                program, env={k: v for k, v in env.items() if k != missing}
            )
            assert await asyncio.wait_for(denied.wait(), 2) == 2

        async with listening(program, HOST, ALUNAN_CONNECT=env["ALUNAN_CONNECT"]) as (
            proc,
            endpoint,
        ):
            uri = f"ws://{endpoint}/"
            # Each outstanding call holds a downstream loan, two message buffers
            # and one outbound stream. Complete them in reverse admission order.
            peers = {}
            for i in range(8):
                data = f"message {i}"
                pending[data] = asyncio.Event()
                peer = await connect(uri, proxy=None)
                peers[data] = peer
                await peer.send(data)
                assert await requests.get() == data

            async with connect(uri, proxy=None) as active:
                for data in ["café", bytes(range(256)) * 4096]:
                    await active.send([data[:1], data[1:]])
                    assert await requests.get() == data
                    assert await active.recv() == data[::-1]
                    assert await finished.get() == (data, 1000)
                    pong = await active.ping(b"downstream")
                    await pong

            for data in reversed(peers):
                pending[data].set()
                peer = peers[data]
                assert await peer.recv() == data[::-1]
                assert await finished.get() == (data, 1000)
                await peer.close()
                assert peer.close_code == 1000
            async with connect(uri, proxy=None) as abandoned:
                await abandoned.send("no reply")
                assert await requests.get() == "no reply"
                await abandoned.wait_closed()
                assert abandoned.close_code == 1011
                assert await finished.get() == ("no reply", 1000)
            async with connect(uri, proxy=None) as stalled:
                await stalled.send("late close")
                assert await requests.get() == "late close"
                try:
                    assert await stalled.recv() == "delivered"
                    await asyncio.wait_for(stalled.wait_closed(), 4.5)
                    assert stalled.close_code == 1011
                finally:
                    resume.set()
                assert (await finished.get())[0] == "late close"
            print("upstream traffic did not extend the close deadline")
            async with (
                connect(uri, proxy=None, ping_interval=None) as idle,
                connect(uri, proxy=None, ping_interval=None) as stalled,
            ):
                started = asyncio.get_running_loop().time()
                await stalled.send("late reply")
                assert await requests.get() == "late reply"
                await asyncio.wait_for(stalled.wait_closed(), 35)
                elapsed = asyncio.get_running_loop().time() - started
                assert elapsed >= 29 and stalled.close_code == 1011, (elapsed, stalled.close_code)
                assert await finished.get() == ("late reply", 1006)
                await idle.send("after timeout")
                assert await requests.get() == "after timeout"
                assert await idle.recv() == "tuoemit retfa"
                assert await finished.get() == ("after timeout", 1000)
                print(f"upstream reply expired after {elapsed:.2f}s, idle peer still usable")
            for _ in range(100):
                if await asyncio.to_thread(sockets, proc.pid) == 1:
                    break
                await asyncio.sleep(0.03)
            else:
                raise AssertionError("relay retained sockets")
            print(
                "8 parked calls, fragmented text and 1 MiB binary replies, only the listener remains"
            )

            async with (
                connect(uri, proxy=None) as idle,
                connect(uri, proxy=None) as busy,
            ):
                await busy.send("shutdown")
                assert await requests.get() == "shutdown"
                proc.terminate()
                assert await asyncio.wait_for(proc.wait(), 3) == 0
                await asyncio.gather(idle.wait_closed(), busy.wait_closed())
                assert idle.close_code == busy.close_code == 1001
                assert await finished.get() == ("shutdown", 1001)
            print(
                "shutdown sent 1001 on both legs of a blocked exchange and to an idle peer"
            )


async def chain(program, binaries, downstream, upstream):
    async with (
        listening(binaries / "server", upstream, ALUNAN_THREADS="all") as (_, server),
        listening(program, downstream, ALUNAN_CONNECT=server) as (_, relay),
    ):

        async def exchange(tag):
            data = bytes([tag]) * 1048576
            client = await asyncio.create_subprocess_exec(
                binaries / "client",
                relay,
                "/",
                "--binary-stdin",
                env=dict(BASE, ALUNAN_CONNECT=relay),
                stdin=asyncio.subprocess.PIPE,
                stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.PIPE,
            )
            try:
                reply, err = await client.communicate(data)
                assert client.returncode == 0 and not err, (
                    tag,
                    client.returncode,
                    err,
                )
                assert reply == data, tag
            finally:
                if client.returncode is None:
                    client.kill()
                    await client.wait()

        async with asyncio.TaskGroup() as group:
            for tag in range(12):
                group.create_task(exchange(tag))
        print(
            f"12 Alunan clients received distinct 1 MiB echoes via {downstream} to {upstream}"
        )


async def main():
    program = (
        sys.argv[1] if len(sys.argv) > 1 else "target/aarch64-apple-darwin/relay/relay"
    )
    await asyncio.wait_for(outbound_capacity(program), 10)
    if len(sys.argv) > 3:
        await asyncio.wait_for(partial_write(sys.argv[3]), 10)
    await asyncio.wait_for(exercise(program), 65)
    if len(sys.argv) > 2:
        for downstream, upstream in [
            (HOST, HOST),
            (HOST, "::1"),
            ("::1", HOST),
            ("::1", "::1"),
        ]:
            await asyncio.wait_for(
                chain(program, Path(sys.argv[2]), downstream, upstream), 30
            )


if __name__ == "__main__":
    asyncio.run(main())
