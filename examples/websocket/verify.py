# /// script
# requires-python = ">=3.11"
# dependencies = ["websockets==17.4"]
# ///
"""Run with uv run verify.py after alunan build --locked."""
import asyncio
import base64
from contextlib import asynccontextmanager
import hashlib
import os
from pathlib import Path
import signal
import socket
import struct
import subprocess
import sys

from websockets.asyncio.client import connect
from websockets.asyncio.server import serve

BIN = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent / "target/aarch64-apple-darwin/websocket"
HOST = "127.0.0.1"
BASE = {k: v for k, v in os.environ.items() if not k.startswith("ALUNAN_")}


def unused_port():
    with socket.socket() as sock:
        sock.bind((HOST, 0))
        return sock.getsockname()[1]


async def client(port, message, binary=False, status=0, stdin=None):
    address = f"{HOST}:{port}"
    args = [BIN / "client", address, "/echo", message]
    if binary:
        args.append("--binary")
    proc = await asyncio.create_subprocess_exec(*args, env=dict(BASE, ALUNAN_CONNECT=address),
                                                stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE)
    try:
        out, _ = await asyncio.wait_for(proc.communicate(stdin), 6)
        assert proc.returncode == status, (proc.returncode, out[:50])
        return out
    finally:
        if proc.returncode is None:
            proc.kill()
            await proc.wait()


async def independent_server():
    seen = []

    async def echo(peer):
        assert peer.request.path == "/echo"
        data = await peer.recv()
        seen.append(data)
        pong = await peer.ping(b"independent")
        await asyncio.wait_for(pong, 3)
        await peer.send([data[:1], data[1:]])
        await peer.wait_closed()
        assert peer.close_code == 1000

    async with serve(echo, HOST, 0, compression=None) as server:
        port = server.sockets[0].getsockname()[1]
        assert await client(port, "café") == "café".encode()
        assert await client(port, "abc", True) == b"abc"
        payload = bytes(range(256)) * 4096
        assert await client(port, "--binary-stdin", stdin=payload) == payload
        await client(port, "--binary-stdin", stdin=payload + b"x", status=2)
    assert seen == ["café", b"abc", payload]

    async def wrong_accept(reader, writer):
        await reader.readuntil(b"\r\n\r\n")
        writer.write(b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\n"
                     b"Upgrade: websocket\r\nSec-WebSocket-Accept: wrong\r\n\r\n")
        await writer.drain()
        writer.close()

    async with await asyncio.start_server(wrong_accept, HOST, 0) as bad:
        await client(bad.sockets[0].getsockname()[1], "rejected", status=1)


async def client_protocol_errors():
    async def masked(reader, opcode):
        head, size = await reader.readexactly(2)
        assert head == opcode and 128 <= size <= 253
        key = await reader.readexactly(4)
        data = await reader.readexactly(size - 128)
        return bytes(b ^ key[i % 4] for i, b in enumerate(data))

    async def exchange(reader, writer, invalid):
        request = await reader.readuntil(b"\r\n\r\n")
        key = request.split(b"Sec-WebSocket-Key: ")[1].split(b"\r\n")[0]
        assert len(base64.b64decode(key, validate=True)) == 16
        proof = hashlib.sha1(key + b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest()
        writer.write(b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\n"
                     b"Upgrade: websocket\r\nSec-WebSocket-Accept: " + base64.b64encode(proof) + b"\r\n\r\n")
        assert await masked(reader, 129) == b"test"
        writer.write(invalid)
        await writer.drain()
        return await masked(reader, 136)

    for invalid, expected in [
        (frame(129, b"wrong mask"), 1002),
        (b"\x81\x01\xff", 1007),
        (b"\x88\x02\x03\xe8", 1000),
        (b"\x82\x7f" + struct.pack("!Q", 1 << 63), 1002),
        (b"\x82\x7f" + struct.pack("!Q", 1048577), 1009),
    ]:
        result = asyncio.get_running_loop().create_future()

        async def handler(reader, writer):
            try:
                result.set_result(await exchange(reader, writer, invalid))
            except Exception as error:
                result.set_exception(error)
            finally:
                writer.close()

        async with await asyncio.start_server(handler, HOST, 0) as bad:
            assert await client(bad.sockets[0].getsockname()[1], "test", status=1) == b""
            assert await asyncio.wait_for(result, 2) == struct.pack("!H", expected)


def upgrade(key=b"dGhlIHNhbXBsZSBub25jZQ=="):
    return (b"GET / HTTP/1.1\r\nHost: localhost\r\nUpGrAdE: websocket\r\n"
            b"Connection: keep-alive, Upgrade\r\nSec-WebSocket-Key: " + key +
            b"\r\nSec-WebSocket-Version: 13\r\n\r\n")


async def raw(port, key=b"dGhlIHNhbXBsZSBub25jZQ=="):
    reader, writer = await asyncio.open_connection(HOST, port)
    request = upgrade(key)
    writer.write(request)
    await writer.drain()
    headers = await reader.readuntil(b"\r\n\r\n")
    if len(key) != 24:
        assert headers.startswith(b"HTTP/1.1 400")
    else:
        accept = base64.b64encode(hashlib.sha1(key + b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest())
        assert headers.startswith(b"HTTP/1.1 101") and accept in headers, headers
    return reader, writer


def frame(op, data):
    mask = os.urandom(4)
    size = len(data)
    if size < 126:
        header = bytes([op, size | 128])
    elif size < 65536:
        header = bytes([op, 254]) + struct.pack("!H", size)
    else:
        header = bytes([op, 255]) + struct.pack("!Q", size)
    return header + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(data))


async def invalid_headers(port):
    for old, new in [
        (b"GET /", b"GET /not valid"),
        (b"GET /", b"GET /#fragment"),
        (b"keep-alive, Upgrade", b"keep-alive Upgrade"),
        (b"websocket", b"other websocket"),
        (b"Host: localhost", b"Host: a b"),
        (b"Host: localhost", b"Host: a\r\nHost: b"),
        (b"Host:", b"Bad(name: t\r\nHost:"),
        (b"Host:", b"Bad: a\x00b\r\nHost:"),
        (b"Host:", b"Content-Length: 9\r\nHost:"),
    ]:
        reader, writer = await asyncio.open_connection(HOST, port)
        try:
            writer.write(upgrade().replace(old,new))
            reply = await reader.readuntil(b"\r\n\r\n")
            assert reply.startswith(b"HTTP/1.1 400"), (new, reply)
        finally:
            writer.close()
            await writer.wait_closed()


async def parallel_handshakes(port, pid, workers):
    # A worker cannot park a half-read upgrade. Seeing all descriptors
    # at this barrier proves every worker accepted a connection.
    peers = await asyncio.gather(*(asyncio.open_connection(HOST, port) for _ in range(workers)))
    try:
        for _, writer in peers:
            writer.write(upgrade()[:-1])
        for _ in range(50):
            if len(descriptors(pid)) == workers + 1:
                break
            await asyncio.sleep(.02)
        else:
            raise AssertionError("not all workers accepted a partial handshake")
        for _, writer in peers:
            writer.write(b"\n")
        replies = await asyncio.wait_for(asyncio.gather(
            *(r.readuntil(b"\r\n\r\n") for r, _ in peers)), 3)
        assert all(r.startswith(b"HTTP/1.1 101") for r in replies)
    finally:
        for _, writer in peers:
            writer.close()
        await asyncio.gather(*(writer.wait_closed() for _, writer in peers))
    print(f"all {workers} workers completed simultaneous upgrades", flush=True)


async def framing(port):
    reader, writer = await raw(port)
    writer.write(frame(1, b"\xf0\x9f") + frame(137, b"?") + frame(128, b"\x8c\x8d"))
    assert await reader.readexactly(9) == b"\x8a\x01?\x81\x04\xf0\x9f\x8c\x8d"
    writer.write(frame(136, b"\x03\xe8bye"))
    assert await reader.readexactly(7) == b"\x88\x05\x03\xe8bye"
    writer.close()
    _, writer = await raw(port, b"invalid")
    writer.close()
    for data, code in [
        (b"\x81\x00", 1002), (frame(193, b""), 1002), (frame(128, b""), 1002),
        (frame(137, b"a" * 126), 1002), (frame(9, b""), 1002),
        (frame(136, b"\x01"), 1002), (frame(136, b"\x03\xed"), 1002),
        (frame(129, b"\xff"), 1007), (frame(136, b"\x03\xe8\xff"), 1007),
        (b"\x82\xff" + struct.pack("!Q", 1 << 63), 1002),
        (b"\x82\xfe\x00\x02", 1002), (b"\x82\xff" + struct.pack("!Q", 1048577), 1009),
    ]:
        reader, writer = await raw(port)
        writer.write(data)
        actual = await reader.readexactly(4)
        assert actual == struct.pack("!BBH", 136, 2, code), (data[:8], actual)
        writer.close()


@asynccontextmanager
async def blocked_reader(port):
    reader, writer = await raw(port)
    sock = writer.get_extra_info("socket")
    # The producer sends more than either kernel can buffer.
    sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 131072)
    sock.setsockopt(socket.SOL_SOCKET, socket.SO_SNDBUF, 131072)
    writer.transport.pause_reading()
    block = frame(130, bytes(131072))

    async def pressure():
        for _ in range(256):
            writer.write(block)
            await writer.drain()

    producer = asyncio.create_task(pressure())
    try:
        await asyncio.sleep(.35)
        assert not producer.done(), "sender never experienced backpressure"
        yield reader, writer, producer
    finally:
        producer.cancel()
        writer.transport.abort()
        await asyncio.gather(producer, return_exceptions=True)


async def slow_reader(port, uri, workers):
    async with blocked_reader(port) as (reader, writer, producer):
        if workers > 1:
            async with connect(uri, proxy=None) as peer:
                await peer.send("other connection")
                assert await asyncio.wait_for(peer.recv(), 2) == "other connection"
        writer.transport.resume_reading()
        for _ in range(256):
            assert await reader.readexactly(10) == b"\x82\x7f" + struct.pack("!Q", 131072)
            assert await reader.readexactly(131072) == bytes(131072)
        await producer


def descriptors(pid):
    if sys.platform == "linux":
        sockets = []
        for fd in Path(f"/proc/{pid}/fd").iterdir():
            try:
                if os.readlink(fd).startswith("socket:"):
                    sockets.append(fd.name)
            except FileNotFoundError:
                pass
        return sockets
    result = subprocess.run(["lsof", "-nP", "-a", "-p", str(pid), "-iTCP", "-Ff"],
                            capture_output=True, text=True, check=True)
    return [s for s in result.stdout.splitlines() if s.startswith("f")]


async def exercise(port, proc):
    uri = f"ws://{HOST}:{port}/echo"
    for _ in range(100):
        if proc.returncode is not None:
            raise RuntimeError(f"server exited {proc.returncode}")
        try:
            async with connect(uri, proxy=None):
                break
        except ConnectionRefusedError:
            await asyncio.sleep(.03)
    else:
        raise TimeoutError("server startup")
    if sys.platform == "linux":
        workers = len(os.sched_getaffinity(0))
        threads = list(Path(f"/proc/{proc.pid}/task").iterdir())
    else:
        workers = os.sysconf("SC_NPROCESSORS_ONLN")
        threads = subprocess.check_output(["ps", "-M", "-p", str(proc.pid)], text=True).splitlines()[1:]
    assert len(threads) == workers + 1, (len(threads), workers)
    print(f"{workers} workers plus launcher", flush=True)
    await parallel_handshakes(port,proc.pid,workers)
    await invalid_headers(port)
    assert await client(port, "hello") == b"hello"
    async with connect(uri, proxy=None) as peer:
        for message in ["", "café", b"", *[os.urandom(n) for n in (125, 126, 65535, 65536, 1048576)]]:
            await peer.send(message)
            assert await peer.recv() == message
    await framing(port)
    print("both client/server directions, protocol boundaries and malformed frames passed", flush=True)
    peers = await asyncio.gather(*(connect(uri, proxy=None) for _ in range(4 * workers)))
    for i, peer in enumerate(peers):
        await peer.send(f"worker {i}")
    assert await asyncio.gather(*(p.recv() for p in peers)) == [f"worker {i}" for i in range(len(peers))]
    await asyncio.gather(*(p.close() for p in peers))
    print(f"{len(peers)} concurrent peers passed", flush=True)
    await slow_reader(port, uri, workers)
    print("32 MiB slow reader resumed" + (", other connection progressed" if workers > 1 else ""), flush=True)
    for _ in range(40):
        _, writer = await raw(port)
        writer.write(b"\x82\xfe")
        writer.transport.abort()
    await asyncio.sleep(.3)
    remaining = descriptors(proc.pid)
    assert len(remaining) == 1, remaining
    print("only listener remains after disconnects", flush=True)
    live = await asyncio.gather(*(connect(uri, proxy=None) for _ in range(2 * workers)))
    async with blocked_reader(port):
        if workers > 1:
            reader, partial = await asyncio.open_connection(HOST, port)
            partial.write(b"GET /")
            await partial.drain()
            await asyncio.sleep(.1)
        proc.send_signal(signal.SIGTERM)
        assert await asyncio.wait_for(proc.wait(), 4) == 0
        if workers > 1:
            await asyncio.wait_for(reader.read(), 1)
            partial.close()
            await partial.wait_closed()
    await asyncio.gather(*(peer.wait_closed() for peer in live))
    assert all(p.close_code == 1001 for p in live), [p.close_code for p in live]
    print(f"shutdown interrupted a blocked write and closed {len(live)} peers with 1001", flush=True)


async def main():
    await independent_server()
    await client_protocol_errors()
    port = unused_port()
    address = f"{HOST}:{port}"
    env = dict(BASE, ALUNAN_THREADS="all", ALUNAN_LISTEN=address)
    for denied in ["ALUNAN_THREADS", "ALUNAN_LISTEN"]:
        result = await asyncio.create_subprocess_exec(BIN / "server", env={k: v for k, v in env.items() if k != denied})
        assert await asyncio.wait_for(result.wait(), 2) == 2
    server = await asyncio.create_subprocess_exec(BIN / "server", env=env)
    try:
        await asyncio.wait_for(exercise(port, server), 45)
    finally:
        if server.returncode is None:
            server.kill()
            await server.wait()
    with socket.socket() as probe:
        probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        probe.bind((HOST, port))


if __name__ == "__main__":
    asyncio.run(main())
