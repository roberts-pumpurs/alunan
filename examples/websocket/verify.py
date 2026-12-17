# /// script
# requires-python = ">=3.11"
# dependencies = ["websockets==17.4"]
# ///
"""Run with uv run verify.py after alunan build --locked."""
import asyncio
import base64
import hashlib
import os
import select
import signal
import socket
import struct
import subprocess
import sys
import tempfile
from contextlib import asynccontextmanager
from pathlib import Path

from websockets.asyncio.client import connect
from websockets.asyncio.server import serve

BIN = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent / "target/aarch64-apple-darwin/websocket"
FAULTS = {"FAIL_ADOPTION", "TRACE_WORKERS", "EXPIRE_UPGRADE", "EXPIRE_REPLY", "EXPIRE_CLOSE", "EXPIRE_SEND", "FAIL_SEND"}
BASE = {k: v for k, v in os.environ.items() if not k.startswith("ALUNAN_") and k not in FAULTS}


def worker_count():
    if sys.platform == "linux":
        return len(os.sched_getaffinity(0))
    return os.sysconf("SC_NPROCESSORS_ONLN")


def endpoint(port):
    return f"[{HOST}]:{port}" if FAMILY == socket.AF_INET6 else f"{HOST}:{port}"


def unused_port():
    with socket.socket(FAMILY) as sock:
        sock.bind((HOST, 0))
        return sock.getsockname()[1]


async def client(port, message, binary=False, status=0, stdin=None, diagnostic=b"", executable=BIN / "client",
                 fail_send=False, stdout=asyncio.subprocess.PIPE, host_header=None, resolve=None, path="/echo",
                 expire_upgrade=False, expire_reply=False, expire_close=False, expire_send=None,
                 close_stdout=False):
    address = endpoint(port)
    args = [executable, address if host_header is None else host_header, path, message]
    if binary:
        args.append("--binary")
    if close_stdout:
        # Leave descriptor 1 available for the TCP socket.
        args = ["/bin/sh", "-c", 'exec "$@" >&-', "client", *args]
    env = dict(BASE, ALUNAN_CONNECT=address)
    if resolve:
        env["ALUNAN_RESOLVE"] = resolve
    if expire_upgrade:
        env["EXPIRE_UPGRADE"] = "1"
    if expire_reply:
        env["EXPIRE_REPLY"] = "1"
    if expire_close:
        env["EXPIRE_CLOSE"] = "1"
    if expire_send:
        env["EXPIRE_SEND"] = expire_send
    if fail_send:
        env["FAIL_SEND"] = "1"
    proc = await asyncio.create_subprocess_exec(*args, env=env,
                                                stdin=asyncio.subprocess.PIPE, stdout=stdout,
                                                stderr=asyncio.subprocess.PIPE)
    try:
        out, err = await asyncio.wait_for(proc.communicate(stdin), 6)
        assert proc.returncode == status, (proc.returncode, (out or b"")[:50], err)
        assert err == diagnostic, err
        return out
    finally:
        if proc.returncode is None:
            proc.kill()
            await proc.wait()


async def reject_invalid_arguments():
    # Keep the accept queue untouched so even a connect followed by EOF is visible.
    with socket.socket(FAMILY) as listener:
        listener.bind((HOST, 0))
        listener.listen()
        port = listener.getsockname()[1]
        for program in ["client", "named"]:
            resolve = f"localhost:{port}" if program == "named" else None
            for host, path, diagnostic in [
                ("", "/", b"Invalid WebSocket Host argument\n"),
                ("bad host", "/", b"Invalid WebSocket Host argument\n"),
                ("user@host", "/", b"Invalid WebSocket Host argument\n"),
                ("[1::2::3]", "/", b"Invalid WebSocket Host argument\n"),
                ("host:65536", "/", b"Invalid WebSocket Host argument\n"),
                ("a" * 8185, "/", b"Invalid WebSocket Host argument\n"),
                ("host", "relative", b"Invalid WebSocket request path\n"),
                ("host", "/echo#fragment", b"Invalid WebSocket request path\n"),
                ("host", "/bad%G0", b"Invalid WebSocket request path\n"),
                ("host", "/bad\\path", b"Invalid WebSocket request path\n"),
                ("host", "/" * 8178, b"Invalid WebSocket request path\n"),
            ]:
                assert await client(port, "test", status=2, diagnostic=diagnostic,
                                    executable=BIN / program, resolve=resolve, host_header=host,
                                    path=path) == b""
                assert not select.select([listener], [], [], 0)[0], (program, diagnostic)
            # Keep stdin open. An invalid path must fail before reading any payload.
            env = dict(BASE, ALUNAN_CONNECT=endpoint(port))
            if resolve:
                env["ALUNAN_RESOLVE"] = resolve
            proc = await asyncio.create_subprocess_exec(
                BIN / program, "host", "relative", "--binary-stdin", env=env,
                stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.PIPE)
            try:
                assert await asyncio.wait_for(proc.wait(), 3) == 2
                assert await proc.stdout.read() == b""
                assert await proc.stderr.read() == b"Invalid WebSocket request path\n"
                assert not select.select([listener], [], [], 0)[0], program
            finally:
                proc.stdin.close()
                if proc.returncode is None:
                    proc.kill()
                    await proc.wait()
            for data, offset in [(b"\xff", 0), ("é".encode() * 50 + b"\xc2", 100)]:
                diagnostic = f"Invalid UTF-8 at byte {offset}\n".encode()
                assert await client(port, data, status=1, diagnostic=diagnostic,
                                    executable=BIN / program, resolve=resolve) == b""
                assert not select.select([listener], [], [], 0)[0], program


async def independent_server(failing_close):
    seen = []
    closes = []

    async def echo(peer):
        assert peer.request.path == "/echo"
        data = await peer.recv()
        assert peer.request.headers["Host"] == ("virtual.example" if data == "virtual" else endpoint(port))
        seen.append(data)
        pong = await peer.ping(b"independent")
        await asyncio.wait_for(pong, 3)
        await peer.send([data[:1], data[1:]])
        await peer.wait_closed()
        closes.append(peer.close_code)

    async with serve(echo, HOST, 0, compression=None) as server:
        port = server.sockets[0].getsockname()[1]
        assert await client(port, "virtual", host_header="virtual.example") == b"virtual"
        assert await client(port, "virtual", host_header="virtual.example", executable=BIN / "named",
                            resolve=f"localhost:{port}") == b"virtual"
        assert await client(port, "denied", executable=BIN / "named", resolve=f"localhost:{port % 65535 + 1}",
                            status=2, diagnostic=b"No resolved TCP address permitted\n") == b""
        assert await client(port, "café") == "café".encode()
        assert await client(port, "abc", True) == b"abc"
        assert await client(port, b"\xff", True) == b"\xff"
        assert await client(port, "--binary-stdin", stdin=b"") == b""
        payload = bytes(range(256)) * 4096
        assert await client(port, "--binary-stdin", stdin=payload) == payload
        assert await client(port, "--binary-stdin", stdin=payload + b"x", status=2,
                            diagnostic=b"Standard input exceeds 1 MiB\n") == b""
        if failing_close:
            assert await client(port, "done", executable=failing_close, status=2,
                                diagnostic=b"TCP close failed\n") == b"done"
    expected = ["virtual", "virtual", "café", b"abc", b"\xff", b"", payload]
    if failing_close:
        expected.append("done")
    assert seen == expected
    assert closes == [1000] * len(seen), closes

    async def wrong_accept(reader, writer):
        await reader.readuntil(b"\r\n\r\n")
        writer.write(b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\n"
                     b"Upgrade: websocket\r\nSec-WebSocket-Accept: wrong\r\n\r\n")
        await writer.drain()
        writer.close()

    async with await asyncio.start_server(wrong_accept, HOST, 0) as bad:
        assert await client(bad.sockets[0].getsockname()[1], "rejected", status=1,
                            diagnostic=b"WebSocket upgrade failed\n") == b""
        if failing_close:
            assert await client(bad.sockets[0].getsockname()[1], "expired", executable=failing_close,
                                expire_upgrade=True, status=2,
                                diagnostic=b"WebSocket upgrade timed out\nTCP close failed\n") == b""
            assert await client(bad.sockets[0].getsockname()[1], "rejected", executable=failing_close, status=2,
                                diagnostic=b"WebSocket upgrade failed\nTCP close failed\n") == b""
    if failing_close:
        prefix = asyncio.get_running_loop().create_future()

        async def partial_request(reader, writer):
            prefix.set_result(await reader.read())
            writer.close()
            await writer.wait_closed()

        async with await asyncio.start_server(partial_request, HOST, 0) as slow:
            assert await client(slow.sockets[0].getsockname()[1], "test", executable=failing_close,
                                expire_send="upgrade", status=2,
                                diagnostic=b"WebSocket upgrade timed out\nTCP close failed\n") == b""
            assert await asyncio.wait_for(prefix, 2) == b"GET "
        assert await client(unused_port(), "refused", executable=failing_close, status=2,
                            diagnostic=b"TCP connection setup and close failed\n") == b""
        print("client retained reply, exchange failure and setup failure across interrupted close", flush=True)
    assert await client(unused_port(), "refused", status=2,
                        diagnostic=b"TCP connection refused\n") == b""


def fill_headers(fields, ending):
    # The opening line has its own budget. Keep both padding lines within 8 KiB.
    first = b"X: " + b"a" * 8187 + b"\r\n"
    # Withhold the blank line and leave only one byte for it.
    size = 16383 if ending == b"\r\n" else 16384
    second = b"Y: " + b"b" * (size - len(fields) - len(first) - 3 - len(ending))
    result = fields + first + second + ending
    assert len(result) == size
    return result


async def client_protocol_errors(failing_close):
    async def masked(reader, opcode):
        head, size = await reader.readexactly(2)
        assert head == opcode and 128 <= size <= 253
        key = await reader.readexactly(4)
        data = await reader.readexactly(size - 128)
        return bytes(b ^ key[i % 4] for i, b in enumerate(data))

    @asynccontextmanager
    async def exchange(diagnostic, output=b"", status=1, message="test", upgrade_value=b"WebSocket",
                       ending=None, **options):
        accepted = asyncio.get_running_loop().create_future()

        def connected(reader, writer):
            accepted.set_result((reader, writer))

        async with asyncio.TaskGroup() as tasks, await asyncio.start_server(connected, HOST, 0) as bad:
            response = tasks.create_task(client(bad.sockets[0].getsockname()[1], message, status=status,
                                                diagnostic=diagnostic, **options))
            reader, writer = await asyncio.wait_for(accepted, 2)
            try:
                async with asyncio.timeout(3):
                    request = await reader.readuntil(b"\r\n\r\n")
                    key = request.split(b"Sec-WebSocket-Key: ")[1].split(b"\r\n")[0]
                    assert len(base64.b64decode(key, validate=True)) == 16
                    proof = hashlib.sha1(key + b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest()
                    accept = b"Sec-WebSocket-Accept: " + base64.b64encode(proof) + b"\r\n"
                    fields = b"Connection: Upgrade\r\n" + accept + b"Upgrade: " + upgrade_value + b"\r\n"
                    if ending is not None:
                        fields = fill_headers(fields, ending)
                    writer.write(b"HTTP/1.1 101 Switching Protocols\r\n" + fields)
                    yield reader, writer, accept
            finally:
                writer.close()
                await writer.wait_closed()
        assert response.result() == output

    # Send the first frame with the terminator. The client must retain it.
    async with exchange(b"", b"ok", status=0, ending=b"\r\n\r\n") as (reader, writer, _):
        writer.write(b"\x81\x02ok")
        assert await masked(reader, 129) == b"test"
        assert await masked(reader, 136) == b"\x03\xe8"
        writer.write(b"\x88\x02\x03\xe8")
    for ending in [b"\r\n", b""]:
        async with exchange(b"WebSocket upgrade failed\n", ending=ending) as (reader, _, _):
            assert await reader.read() == b""

    for extra in [lambda accept: accept, lambda _: b"Sec-WebSocket-Protocol: chat\r\n",
                  lambda _: b"Sec-WebSocket-Extensions: permessage-deflate\r\n",
                  lambda _: b"Upgrade: h2c\r\n", lambda _: b"Upgrade: websocket\r\n",
                  lambda _: b"Connection: bad token\r\n", lambda _: b"Content-Length: 0\r\n"]:
        async with exchange(b"WebSocket upgrade failed\n") as (reader, writer, accept):
            writer.write(extra(accept) + b"\r\n")
            await writer.drain()
            assert await reader.read() == b"", "client sent a frame after a rejected upgrade"

    async with exchange(b"WebSocket upgrade failed\n", upgrade_value=b"websocket, h2c") as (reader, writer, _):
        # Withhold the blank line. The selected protocols already invalidate the response.
        assert await reader.read() == b"", "client sent a frame after multiple protocols were selected"

    protocol = b"Invalid WebSocket frame\n"
    invalid_text = b"Invalid UTF-8 in WebSocket frame\n"
    for invalid, expected, output, diagnostic in [
        (frame(129, b"wrong mask"), 1002, b"", protocol),
        # Withhold the extended length or payload. The header already fails.
        (b"\x89\x7e", 1002, b"", protocol),
        (b"\x88\x01", 1002, b"", protocol),
        (b"\x80\x7f", 1002, b"", protocol),
        (b"\x02\x00\x81\x7e", 1002, b"", protocol),
        (b"\x81\x01\xff", 1007, b"", invalid_text),
        (b"\x01\x01\xff", 1007, b"", invalid_text),
        (b"\x01\x01\xed\x00\x01\xa0", 1007, b"", invalid_text),
        (b"\x01\x01\xf0\x80\x00", 1007, b"", invalid_text),
        (b"\x88\x02\x03\xe8", 1000, b"", b"Peer closed before sending a reply\n"),
        (b"\x82\x7f" + struct.pack("!Q", 1 << 63), 1002, b"", protocol),
        (b"\x82\x7f" + struct.pack("!Q", 1048577), 1009, b"", b"WebSocket reply exceeds 1 MiB\n"),
        # An invalid response to our close must fail without a second close.
        (b"\x81\x01x\x88\x01x", 1000, b"x", protocol),
    ]:
        async with exchange(diagnostic, output) as (reader, writer, _):
            writer.write(b"\r\n")
            assert await masked(reader, 129) == b"test"
            writer.write(invalid)
            await writer.drain()
            assert await masked(reader, 136) == struct.pack("!H", expected)
            assert await reader.read() == b"", "client sent bytes after close"

    async with exchange(b"", "🌍".encode(), status=0) as (reader, writer, _):
        writer.write(b"\r\n")
        assert await masked(reader, 129) == b"test"
        writer.write(b"\x01\x01\xf0\x00\x01\x9f\x89\x01p")
        assert await masked(reader, 138) == b"p"
        writer.write(b"\x00\x00\x00\x01\x8c\x80\x01\x8d")
        assert await masked(reader, 136) == b"\x03\xe8"
        writer.write(b"\x88\x02\x03\xe8")
        assert await reader.read() == b""

    for partial, diagnostic in [
        (b"", b"Peer disconnected without a WebSocket close\n"),
        (b"\x81\x02x", b"Could not read WebSocket frame\n"),
    ]:
        async with exchange(diagnostic) as (reader, writer, _):
            writer.write(b"\r\n")
            assert await masked(reader, 129) == b"test"
            writer.write(partial)
            writer.write_eof()
            assert await reader.read() == b""

    r, w = os.pipe()
    os.close(r)
    with os.fdopen(w, "wb", buffering=0) as broken:
        async with exchange(b"Could not write reply to standard output\n",
                            output=None, stdout=broken) as (reader, writer, _):
            writer.write(b"\r\n")
            assert await masked(reader, 129) == b"test"
            writer.write(b"\x81\x01x")
            assert await reader.read() == b""

    async with exchange(b"Could not write reply to standard output\n",
                        close_stdout=True) as (reader, writer, _):
        writer.write(b"\r\n")
        assert await masked(reader, 129) == b"test"
        writer.write(b"\x81\x05hello")
        assert await reader.read(1) == b"", "stdout wrote to the connection"

    # Keep answering pings but never deliver a second reply during close.
    async with exchange(b"", b"x", status=0) as (reader, writer, _):
        writer.write(b"\r\n")
        assert await masked(reader, 129) == b"test"
        writer.write(b"\x81\x01x")
        assert await masked(reader, 136) == b"\x03\xe8"
        writer.write(b"\x02\x7e\x00\x7e" + bytes(126) + b"\x89\x01p\x80\x00\x88\x02\x03\xe8")
        assert await masked(reader, 138) == b"p"
        assert await reader.read() == b""

    if failing_close:
        # A control frame can time out after the header but before its mask.
        for mode, incoming, header, output in [
            ("pong", b"\x89\x01p", b"\x8a\x81", b""),
            ("close", b"\x81\x01x", b"\x88\x82", b"x"),
            ("close", b"\x88\x02\x03\xe8", b"\x88\x82", b""),
        ]:
            async with exchange(b"WebSocket frame write timed out\nTCP close failed\n",
                                output, status=2, executable=failing_close,
                                expire_send=mode) as (reader, writer, _):
                writer.write(b"\r\n")
                assert await masked(reader, 129) == b"test"
                writer.write(incoming)
                assert await reader.read() == header, "unexpected bytes after partial control frame"
        # Expire after one masked chunk, leaving one byte of payload unsent.
        async with exchange(b"WebSocket frame write timed out\nTCP close failed\n",
                            status=2, executable=failing_close, expire_send="frame",
                            message="--binary-stdin", stdin=bytes(16385)) as (reader, writer, _):
            writer.write(b"\r\n")
            assert await reader.readexactly(4) == b"\x82\xfe\x40\x01"
            key = await reader.readexactly(4)
            assert await reader.read() == key * 4096
        # Pings cannot keep a client waiting, even before the first data frame.
        for start in [b"", b"\x01\x01x"]:
            async with exchange(b"WebSocket reply timed out\nTCP close failed\n",
                                status=2, executable=failing_close,
                                expire_reply=True) as (reader, writer, _):
                writer.write(b"\r\n")
                assert await masked(reader, 129) == b"test"
                writer.write(start + b"\x89\x00")
                assert await masked(reader, 138) == b""
                writer.write(b"\x89\x00")
                assert await masked(reader, 138) == b""
                assert await reader.read() == b"", "client sent bytes after reply expiry"
        # Advance to expiry after recv returns the first bytes of a frame.
        for late in [b"\x88", b"\x88\x02", b"\x82\x7e", b"\x8a\x00"]:
            async with exchange(b"WebSocket close timed out\nTCP close failed\n",
                                b"x", status=2, executable=failing_close,
                                expire_close=True) as (reader, writer, _):
                writer.write(b"\r\n")
                assert await masked(reader, 129) == b"test"
                writer.write(b"\x81\x01x")
                assert await masked(reader, 136) == b"\x03\xe8"
                writer.write(late)
                assert await reader.read() == b"", "client sent another close after expiry"
        async with exchange(b"Could not send WebSocket frame\nTCP close failed\n",
                            status=2, executable=failing_close, fail_send=True) as (reader, writer, _):
            writer.write(b"\r\n")
            assert await reader.read() == b""
    print("typed client diagnostics distinguished protocol, read, delivery and cleanup failures", flush=True)


async def blocked_diagnostic():
    # A rejected upgrade must release the socket before reporting the failure.
    accepted = asyncio.get_running_loop().create_future()

    def connected(reader, writer):
        accepted.set_result((reader, writer))

    async with await asyncio.start_server(connected, HOST, 0) as bad:
        address = endpoint(bad.sockets[0].getsockname()[1])
        r, w = os.pipe()
        with os.fdopen(r, "rb", buffering=0), os.fdopen(w, "wb", buffering=0) as sink:
            os.set_blocking(w, False)
            for block in (bytes(4096), b"x"):
                while sink.write(block) is not None:
                    pass
            os.set_blocking(w, True)
            proc = await asyncio.create_subprocess_exec(
                BIN / "client", address, "/", "test", env=dict(BASE, ALUNAN_CONNECT=address),
                stderr=sink, stdout=asyncio.subprocess.PIPE)
            try:
                reader, writer = await asyncio.wait_for(accepted, 3)
                try:
                    await asyncio.wait_for(reader.readuntil(b"\r\n\r\n"), 3)
                    writer.write(b"HTTP/1.1 400 Bad Request\r\n\r\n")
                    await writer.drain()
                    assert await asyncio.wait_for(reader.read(), 3) == b""
                    assert proc.returncode is None and not select.select([], [w], [], 0)[1]
                    proc.send_signal(signal.SIGTERM)
                    assert await asyncio.wait_for(proc.wait(), 3) == 1
                    assert await proc.stdout.read() == b"" and os.get_blocking(w)
                finally:
                    writer.close()
                    await writer.wait_closed()
            finally:
                if proc.returncode is None:
                    proc.kill()
                    await proc.wait()
    print("client closed the socket before a blocked stderr write and stopped on SIGTERM", flush=True)


async def client_pipe_backpressure():
    closed = asyncio.Event()
    data = bytes(range(256)) * 4096

    async def reply(peer):
        assert await peer.recv() == "test"
        await peer.send(data)
        await peer.wait_closed()
        closed.set()

    async with serve(reply, HOST, 0, compression=None) as server:
        address = endpoint(server.sockets[0].getsockname()[1])
        for mode in ["stdin", "stdout", "cancel", "resume"]:
            closed.clear()
            reading = mode == "stdin"
            blocking = mode in ["stdin", "stdout"]
            r, w = os.pipe()
            with os.fdopen(r, "rb", buffering=0) as source, os.fdopen(w, "wb", buffering=0) as sink:
                os.set_blocking(w, blocking)
                if reading:
                    sink.write(b"x")
                proc = await asyncio.create_subprocess_exec(
                    BIN / "client", address, "/echo", "--binary-stdin" if reading else "test",
                    env=dict(BASE, ALUNAN_CONNECT=address),
                    stdin=source if reading else asyncio.subprocess.DEVNULL,
                    stdout=asyncio.subprocess.DEVNULL if reading else sink)
                try:
                    # Wait for an empty input pipe or a full output pipe.
                    for _ in range(300):
                        ready, writable, _ = select.select([source], [sink], [], 0)
                        if (reading and not ready) or (not reading and not writable):
                            break
                        await asyncio.sleep(.01)
                    else:
                        raise TimeoutError("no pipe progress")
                    assert proc.returncode is None
                    assert os.get_blocking(r) and os.get_blocking(w) == blocking
                    if mode == "resume":
                        sink.close()
                        assert await asyncio.wait_for(asyncio.to_thread(source.read), 5) == data
                        assert await asyncio.wait_for(proc.wait(), 3) == 0
                    else:
                        proc.send_signal(signal.SIGINT if reading else signal.SIGTERM)
                        assert await asyncio.wait_for(proc.wait(), 3) == 1
                        assert os.get_blocking(r) and os.get_blocking(w) == blocking
                        if not reading:
                            sink.close()
                            prefix = source.read()
                            assert 0 < len(prefix) < len(data) and data.startswith(prefix)
                    if not reading:
                        await asyncio.wait_for(closed.wait(), 2)
                finally:
                    if proc.returncode is None:
                        proc.kill()
                        await proc.wait()
    print("client resumed a 1 MiB reply, cancelled blocked stdin and stdout and released the connection", flush=True)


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


async def rejected_upgrades(port):
    for version in [b"0", b"12", b"100", b"255", None]:
        reader, writer = await asyncio.open_connection(HOST, port)
        try:
            if version is None:
                writer.write(upgrade()[:-1])
            else:
                writer.write(upgrade().replace(b"Version: 13", b"Version: " + version))
            writer.write_eof()
            reply = await asyncio.wait_for(reader.read(), 2)
            if version is None:
                assert reply == b"", reply
            else:
                headers, body = reply.split(b"\r\n\r\n", 1)
                lines = headers.lower().split(b"\r\n")
                assert lines[0].startswith(b"http/1.1 426 "), reply
                assert b"sec-websocket-version: 13" in lines, reply
                assert b"upgrade: websocket" in lines and not body, reply
        finally:
            writer.close()
            await writer.wait_closed()


async def header_limits(port):
    opening, fields = upgrade()[:-2].split(b"\r\n", 1)
    for ending in [b"\r\n", b"", b"\r\n\r\n"]:
        reader, writer = await asyncio.open_connection(HOST, port)
        try:
            request = opening + b"\r\n" + fill_headers(fields, ending)
            valid = ending == b"\r\n\r\n"
            writer.write(request + (frame(129, b"ok") if valid else b""))
            # No EOF. Both impossible endings must fail before the 10 s deadline.
            async with asyncio.timeout(2):
                reply = await reader.readuntil(b"\r\n\r\n")
                if valid:
                    assert reply.startswith(b"HTTP/1.1 101"), reply
                    assert await reader.readexactly(4) == b"\x81\x02ok"
                else:
                    assert reply.startswith(b"HTTP/1.1 400"), reply
        finally:
            writer.close()
            await writer.wait_closed()


async def upgrade_offers(port):
    reader, writer = await asyncio.open_connection(HOST, port)
    try:
        request = (upgrade().replace(b"GET / ", b"GET https://[::1]:8080/a%20b?x=1 ")
                   .replace(b"UpGrAdE: websocket", b"UpGrAdE: other/2, WebSocket")
                   .replace(b"keep-alive, Upgrade", b"keep-alive\r\nConnection: upGRADE"))
        writer.write(request + frame(129, b"ok"))
        assert (await reader.readuntil(b"\r\n\r\n")).startswith(b"HTTP/1.1 101")
        assert await reader.readexactly(4) == b"\x81\x02ok"
    finally:
        writer.close()
        await writer.wait_closed()


async def invalid_headers(port):
    for old, new in [
        (b"Sec-WebSocket-Version: 13\r\n", b""),
        (b"Sec-WebSocket-Version: 13", b"Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13"),
        (b"Sec-WebSocket-Version: 13", b"Sec-WebSocket-Version: 12\r\nHost: duplicate"),
        (b"Version: 13", b"Version: 13\r\nSec-WebSocket-Version: 12"),
        (b"Version: 13", b"Version: 013"),
        (b"Version: 13", b"Version: 256"),
        (b"Version: 13", b"Version: 13, 12"),
        (b"GET /", b"GET /not valid"),
        (b"GET /", b"GET /#fragment"),
        (b"GET /", b"GET /bad%G0"),
        (b"GET /", b"GET http://user@host/"),
        (b"keep-alive, Upgrade", b"keep-alive Upgrade"),
        (b"keep-alive, Upgrade", b"keep-alive, Upgrade, bad token"),
        (b"keep-alive, Upgrade", b"Upgrade\r\nConnection: bad token"),
        (b"websocket", b"other websocket"),
        (b"websocket", b"websocket, bad/"),
        (b"websocket", b"websocket\r\nUpgrade: bad option"),
        (b"Host: localhost", b"Host: a b"),
        (b"Host: localhost", b"Host: user@host"),
        (b"Host: localhost", b"Host: [1::2::3]"),
        (b"Host: localhost", b"Host: localhost:65536"),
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
    # Leave an incomplete HTTP request per CPU, then exchange a full message.
    peers = await asyncio.gather(*(asyncio.open_connection(HOST, port) for _ in range(workers)))
    try:
        for _, writer in peers:
            writer.write(upgrade()[:-1])
        for _ in range(50):
            if len(descriptors(pid)) == workers + 1:
                break
            await asyncio.sleep(.02)
        else:
            raise AssertionError("partial upgrades were not accepted")
        assert await asyncio.wait_for(client(port, "independent"), 3) == b"independent"
        for _, writer in peers:
            writer.write(b"\n")
        replies = await asyncio.wait_for(asyncio.gather(
            *(r.readuntil(b"\r\n\r\n") for r, _ in peers)), 3)
        assert all(r.startswith(b"HTTP/1.1 101") for r in replies)
    finally:
        for _, writer in peers:
            writer.close()
        await asyncio.gather(*(writer.wait_closed() for _, writer in peers))
    print(f"{workers} partial upgrades allowed a separate exchange", flush=True)


async def interleaved(port, workers):
    # At least two of these messages must share a worker. Finish them in
    # reverse order to expose a shared array cursor or read-ahead buffer.
    peers = await asyncio.gather(*(raw(port) for _ in range(workers + 1)))
    try:
        for i, (_, writer) in enumerate(peers):
            prefix = bytes([i % 251]) * 1048575
            writer.write(frame(2, prefix))
            writer.write(frame(137, b"?"))
        for reader, _ in peers:
            assert await asyncio.wait_for(reader.readexactly(3), 4) == b"\x8a\x01?"
        assert await asyncio.wait_for(client(port, "another"), 3) == b"another"
        for i in reversed(range(len(peers))):
            reader, writer = peers[i]
            writer.write(frame(128, b"!"))
            assert await reader.readexactly(10) == b"\x82\x7f" + struct.pack("!Q", 1048576)
            assert await reader.readexactly(1048576) == bytes([i % 251]) * 1048575 + b"!"
    finally:
        for _, writer in peers:
            writer.close()
        await asyncio.gather(*(writer.wait_closed() for _, writer in peers))
    print("interleaved 1 MiB messages retained their own storage", flush=True)


async def capacity(port, pid, workers):
    # No worker can take a 33rd socket. Fill every slot with a partial
    # request before admitting another client, even on a single CPU.
    limit = workers * 32
    peers = []
    queued = None
    try:
        for _ in range(workers):
            group = await asyncio.gather(*(asyncio.open_connection(HOST, port) for _ in range(32)))
            peers.extend(group)
            for _, writer in group:
                writer.write(upgrade()[:-1])
        for _ in range(80):
            if len(descriptors(pid)) == limit + 1:
                break
            await asyncio.sleep(.025)
        else:
            raise AssertionError(f"only {len(descriptors(pid))-1} of {limit} slots filled")
        queued = asyncio.create_task(client(port, "queued"))
        await asyncio.sleep(.2)
        assert not queued.done(), "admitted a connection over the worker limit"
        reader, writer = peers.pop()
        writer.write(b"\n")
        assert (await reader.readuntil(b"\r\n\r\n")).startswith(b"HTTP/1.1 101")
        writer.write(frame(136, b"\x03\xe8"))
        assert await reader.readexactly(4) == b"\x88\x02\x03\xe8"
        writer.close()
        await writer.wait_closed()
        assert await asyncio.wait_for(queued, 4) == b"queued"
    finally:
        if queued and not queued.done():
            queued.cancel()
            await asyncio.gather(queued, return_exceptions=True)
        for _, writer in peers:
            writer.transport.abort()
    print(f"{limit} occupied slots across {workers} workers, queued client admitted on release", flush=True)


async def framing(port):
    reader, writer = await raw(port)
    writer.write(frame(1, b"\xf0\x9f") + frame(137, b"?") + frame(128, b"\x8c\x8d"))
    assert await reader.readexactly(9) == b"\x8a\x01?\x81\x04\xf0\x9f\x8c\x8d"
    # Split each character at every byte. The empty fragment preserves the tail.
    text = "aé€🌍z".encode()
    writer.write(frame(1, text[:1]) + b"".join(frame(0, bytes([c])) + frame(0, b"")
                                              for c in text[1:]) + frame(128, b""))
    assert await reader.readexactly(2 + len(text)) == bytes([129, len(text)]) + text
    # FragmentCases.interleaved starts text, responds to a ping, then
    # accepts both a nonfinal continuation and a final continuation.
    writer.write(frame(1, b"") + frame(137, b"?") + frame(0, b"a") + frame(128, b"b"))
    assert await reader.readexactly(7) == b"\x8a\x01?\x81\x02ab"
    # The next message starts with an empty binary fragment. Its length
    # cannot distinguish it from an idle connection.
    writer.write(frame(2, b"") + frame(0, b"\xff") + frame(128, b"!"))
    assert await reader.readexactly(4) == b"\x82\x02\xff!"
    writer.write(frame(136, b"\x03\xe8bye"))
    assert await reader.readexactly(7) == b"\x88\x05\x03\xe8bye"
    writer.close()
    _, writer = await raw(port, b"invalid")
    writer.close()
    # EOF midway through a header, length, mask or payload is a lost
    # connection. A complete but malformed length gets a close frame below.
    for partial in [
        b"\x82", b"\x82\xfe\x00", b"\x82\xff" + bytes(7),
        frame(130, b"")[:-1], frame(130, b"abc")[:-1],
    ]:
        reader, writer = await raw(port)
        writer.write(partial)
        writer.write_eof()
        assert await asyncio.wait_for(reader.read(1), 2) == b"", partial
        writer.close()
        await writer.wait_closed()
    for data, code in [
        # The sender stays open without sending the rest of the frame.
        (b"\x89\xfe", 1002), (b"\x8a\xff", 1002), (b"\x88\x81", 1002),
        (b"\x80\xff", 1002), (frame(1, b"a") + b"\x82\xfe", 1002),
        (frame(1, b"\xff"), 1007),
        (frame(1, b"abc\xed") + frame(0, b"\xa0"), 1007),
        (frame(1, b"a\xf4") + frame(0, b"\x90"), 1007),
        (frame(1, b"a\xf0") + frame(0, b"\x9f") + frame(128, b""), 1007),
        (b"\x81\x00", 1002), (frame(193, b""), 1002), (frame(128, b""), 1002),
        (frame(1, b"") + frame(130, b"second start"), 1002),
        (frame(2, b"binary") + frame(129, b"second start"), 1002),
        (frame(1, b"\xf0") + frame(128, b"bad"), 1007),
        (frame(131, b""), 1002), (frame(139, b""), 1002),
        (frame(137, b"a" * 126), 1002), (frame(9, b""), 1002),
        (frame(136, b"\x01"), 1002), (frame(136, b"\x03\xed"), 1002),
        (frame(129, b"\xff"), 1007), (frame(136, b"\x03\xe8\xff"), 1007),
        (b"\x82\xff" + struct.pack("!Q", 1 << 63), 1002),
        (b"\x82\xfe\x00\x02", 1002), (b"\x82\xff" + struct.pack("!Q", 1048577), 1009),
    ]:
        reader, writer = await raw(port)
        writer.write(data)
        actual = await asyncio.wait_for(reader.readexactly(4), 2)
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


async def slow_reader(port, uri):
    async with blocked_reader(port) as (reader, writer, producer):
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
    uri = f"ws://{endpoint(port)}/echo"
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
    workers = worker_count()
    if sys.platform == "linux":
        threads = list(Path(f"/proc/{proc.pid}/task").iterdir())
    else:
        listing = await asyncio.to_thread(subprocess.check_output, ["ps", "-M", "-p", str(proc.pid)], text=True)
        threads = listing.splitlines()[1:]
    assert len(threads) == workers + 1, (len(threads), workers)
    print(f"worker count {workers}, plus launcher", flush=True)
    await parallel_handshakes(port, proc.pid, workers)
    await capacity(port, proc.pid, workers)
    await rejected_upgrades(port)
    await header_limits(port)
    await invalid_headers(port)
    await upgrade_offers(port)
    assert await client(port, "escaped", host_header="[::ffff:192.0.2.1]:65535",
                        path="/a%20b?x=%2f") == b"escaped"
    assert await client(port, "hello") == b"hello"
    # Both HTTP lines occupy exactly 8192 bytes including CRLF.
    assert await client(port, "limits", host_header="a" * 8184, path="/" * 8177) == b"limits"
    assert await client(port, "named", executable=BIN / "named", resolve=f"localhost:{port}") == b"named"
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
    await interleaved(port, workers)
    await slow_reader(port, uri)
    print("32 MiB slow reader resumed, other connection progressed", flush=True)
    for _ in range(40):
        _, writer = await raw(port)
        writer.write(b"\x82\xfe")
        writer.transport.abort()
    await asyncio.sleep(.3)
    remaining = descriptors(proc.pid)
    assert len(remaining) == 1, remaining
    print("only listener remains after disconnects", flush=True)
    live = await asyncio.gather(*(connect(uri, proxy=None) for _ in range(2 * workers)))
    incomplete = []
    for data in [b"\x82", b"\x82\xfe\x00", frame(130, b"body")[:-1]]:
        reader, writer = await raw(port)
        writer.write(data)
        await writer.drain()
        incomplete.append((reader, writer))
    async with blocked_reader(port):
        reader, partial = await asyncio.open_connection(HOST, port)
        partial.write(b"GET /")
        await partial.drain()
        await asyncio.sleep(.1)
        proc.send_signal(signal.SIGTERM)
        assert await asyncio.wait_for(proc.wait(), 4) == 0
        assert await asyncio.wait_for(reader.read(), 1) == b""
        partial.close()
        await partial.wait_closed()
    for reader, writer in incomplete:
        assert await asyncio.wait_for(reader.read(), 1) == b"\x88\x02\x03\xe9"
        writer.close()
        await writer.wait_closed()
    await asyncio.gather(*(peer.wait_closed() for peer in live))
    assert all(p.close_code == 1001 for p in live), [p.close_code for p in live]
    print(f"shutdown interrupted a blocked write and closed {len(live)} peers with 1001", flush=True)


async def first_peer(port, upgraded):
    for _ in range(100):
        try:
            if upgraded:
                return await raw(port)
            return await asyncio.open_connection(HOST, port)
        except ConnectionRefusedError:
            await asyncio.sleep(.02)
    raise TimeoutError("test server startup")


async def descriptor_pressure():
    # Leave an inherited descriptor above the first free number.
    launcher = """
import os, resource, sys
resource.setrlimit(resource.RLIMIT_NOFILE, (13, 13))
os.dup2(0, 7)
os.execv(sys.argv[1], sys.argv[1:])
"""
    port = unused_port()
    env = dict(BASE, ALUNAN_THREADS="all", ALUNAN_LISTEN=endpoint(port))
    proc = await asyncio.create_subprocess_exec(
        sys.executable, "-c", launcher, BIN / "server", env=env, stdin=asyncio.subprocess.DEVNULL)
    peers = []
    try:
        peers.append(await first_peer(port, True))
        # Account for the loader's descriptors on translated Linux.
        limit = 8
        if sys.platform == "linux":
            used = len(list(Path(f"/proc/{proc.pid}/fd").iterdir()))
            limit = 1 + 13 - used
        assert 2 <= limit <= 8, limit
        for _ in range(limit - 1):
            peers.append(await first_peer(port, True))
        queued, pending = await asyncio.open_connection(HOST, port)
        peers.append((queued, pending))
        pending.write(upgrade())
        try:
            early = await asyncio.wait_for(queued.read(1), .25)
        except TimeoutError:
            pass
        else:
            raise AssertionError(f"expected a pending upgrade, got {early!r}")
        reader, writer = peers[0]
        writer.write(frame(129, b"live"))
        assert await reader.readexactly(6) == b"\x81\x04live"
        reader, writer = peers[1]
        writer.write(frame(136, b"\x03\xe8"))
        assert await reader.read() == b"\x88\x02\x03\xe8"
        writer.close()
        await writer.wait_closed()
        peers.pop(1)
        reply = await asyncio.wait_for(queued.readuntil(b"\r\n\r\n"), 2)
        assert reply.startswith(b"HTTP/1.1 101"), reply
        assert len(descriptors(proc.pid)) == limit + 1
        proc.terminate()
        for reader, _ in peers:
            assert await reader.read() == b"\x88\x02\x03\xe9"
        assert await proc.wait() == 0
    finally:
        if proc.returncode is None:
            proc.kill()
            await proc.wait()
        for _, writer in peers:
            writer.close()
        await asyncio.gather(*(writer.wait_closed() for _, writer in peers),
                             return_exceptions=sys.exception() is not None)
    print(f"{limit} peers at the descriptor limit, queued upgrade admitted on release", flush=True)


async def worker_storage(binary, mode):
    port = unused_port()
    workers = worker_count()
    env = dict(BASE, ALUNAN_THREADS="all", ALUNAN_LISTEN=endpoint(port), TRACE_WORKERS=mode)
    proc = await asyncio.create_subprocess_exec(binary, env=env, stdin=asyncio.subprocess.PIPE,
                                                stdout=asyncio.subprocess.PIPE)
    peers = []
    try:
        if mode == "pressure":
            reader, writer = await first_peer(port, True)
            peers.append((reader, writer))
            proc.terminate()
            assert await reader.read() == b"\x88\x02\x03\xe9"
            assert await proc.wait() == 0
            trace = await proc.stdout.read()
            assert b"P" in trace and trace.replace(b"P", b"") == b"MU", trace
            print("listener paused on ENFILE and resumed the queued upgrade", flush=True)
            return
        if mode in ("runnable", "deadline"):
            reader, writer = await first_peer(port, mode == "runnable")
            peers.append((reader, writer))
            if mode == "runnable":
                payload = bytes(range(256))
                writer.write(frame(130, payload))
                assert await reader.readexactly(260) == b"\x82\x7e\x01\x00" + payload
                writer.write(frame(136, b"\x03\xe8"))
                assert await reader.read() == b"\x88\x02\x03\xe8"
            else:
                assert await reader.read() == b""
            proc.send_signal(signal.SIGTERM)
            assert await proc.wait() == 0
            trace = await proc.stdout.read()
            if mode == "deadline":
                assert trace == b"MIU", trace
            else:
                assert trace.startswith(b"MII") and trace.endswith(b"U") and b"X" not in trace, trace
            print(f"interrupted poll handled {mode} task, {trace!r}", flush=True)
            return
        if mode in ("upgrade", "write", "fragment"):
            reader, writer = await first_peer(port, mode != "upgrade")
            peers.append((reader, writer))
            if mode == "fragment":
                for fragment in [frame(1, b"x"), frame(0, b"")]:
                    writer.write(fragment + frame(137, b""))
                    assert await reader.readexactly(2) == b"\x8a\x00"
            else:
                writer.write(frame(129, b"hello") if mode == "write" else b"GET /echo HTTP/1.1\r\nHost: ")
                await writer.drain()
            expected = b"\x81\x05he" if mode == "write" else b""
            assert await reader.read() == expected
            trace = await proc.stdout.readexactly(3)
            assert trace == b"MTU", trace
            proc.send_signal(signal.SIGTERM)
            assert await proc.wait() == 0
            print(f"partial {mode} expired and released its task", flush=True)
            return
        if mode == "guard":
            reader, writer = await first_peer(port, False)
            peers.append((reader, writer))
            assert await reader.read() == b""
            assert await proc.wait() == 2
            assert await proc.stdout.read() == b"MU"
            return
        # A worker blocked inside the test send cannot run the next task.
        # Keep all N workers there until N distinct connections have arrived.
        for _ in range(workers):
            reader, writer = await first_peer(port, True)
            peers.append((reader, writer))
            writer.write(frame(130, b"together"))
            await writer.drain()
            assert await proc.stdout.readexactly(2) == b"ME"
        proc.stdin.write(b"R" * workers)
        await proc.stdin.drain()
        for reader, _ in peers:
            assert await reader.readexactly(10) == b"\x82\x08together"
        # Observe normal retirement while other connections remain live.
        normal = workers // 2
        for reader, writer in peers[:normal]:
            writer.write(frame(136, b"\x03\xe8"))
            assert await reader.read() == b"\x88\x02\x03\xe8"
        assert await proc.stdout.readexactly(normal) == b"U" * normal
        proc.send_signal(signal.SIGTERM)
        for reader, _ in peers[normal:]:
            assert await reader.read() == b"\x88\x02\x03\xe9"
        assert await proc.wait() == 0
        assert await proc.stdout.read() == b"U" * (workers - normal)
    finally:
        if proc.returncode is None:
            proc.kill()
            await proc.wait()
        proc.stdin.close()
        for _, writer in peers:
            writer.close()
        await asyncio.gather(*(writer.wait_closed() for _, writer in peers),
                             return_exceptions=sys.exception() is not None)
    print(f"concurrent echoes and task releases verified on {workers} worker threads", flush=True)


async def shutdown_faults(binary):
    for mode in ("pressure", "runnable", "deadline", "upgrade", "write", "fragment", "guard"):
        await asyncio.wait_for(worker_storage(binary, mode), 5)
    await asyncio.wait_for(worker_storage(binary, "echo"), 15)
    for request, expected, status in [
        (frame(136, b"\x03\xe8"), b"\x88\x02\x03\xe8", 0),
        (frame(129, b"\xff"), b"\x88\x02\x03\xef", 0),
        (frame(129, b"hello"), b"\x81\x05he", 0),
        (None, b"", 2),
    ]:
        port = unused_port()
        env = dict(BASE, ALUNAN_THREADS="all", ALUNAN_LISTEN=endpoint(port))
        if request is None:
            env["FAIL_ADOPTION"] = "1"
        proc = await asyncio.create_subprocess_exec(binary, env=env)
        try:
            reader, writer = await first_peer(port, request is not None)
            if request is not None:
                writer.write(request)
                await writer.drain()
            reply = await asyncio.wait_for(reader.read(), 3)
            writer.close()
            await writer.wait_closed()
            assert reply == expected, (reply, expected)
            assert await asyncio.wait_for(proc.wait(), 3) == status
        finally:
            if proc.returncode is None:
                proc.kill()
                await proc.wait()
    print("shutdown sent no extra frame and reported a failed socket release", flush=True)


def build_test_binary(output, name, header):
    root = Path(__file__).resolve().parent
    compiler = root.parents[1] / "target/debug/alunan"
    source = subprocess.check_output([compiler, "dump-c", "--locked", "--bin", name], cwd=root)
    subprocess.run(["cc", "-std=c11", "-O1", "-include", root / header,
                    "-x", "c", "-", "-o", output], input=source, check=True)


async def check_grants():
    # A valid grant reaches main and emits usage. No command arguments
    # means even a parser regression cannot initiate a connection.
    async def launch(grant, program="client", **extra):
        proc = await asyncio.create_subprocess_exec(
            BIN / program, env=dict(BASE, ALUNAN_CONNECT=grant, **extra), stderr=asyncio.subprocess.PIPE)
        _, err = await proc.communicate()
        assert proc.returncode == 2, (grant, proc.returncode, err)
        return err

    for grant in [
        "localhost:80", "127.0.0.01:80", "127.00.0.1:80", "0.0.0.0:80",
        "::1:80", "[::1]", "[::1]80", "[::1]:", "[::1]:0", "[::1]:65536",
        "[::1]:+80", "[::1]:80 ", "[::1]x:80", "[::]:80", "[::1%1]:80",
        "[127.0.0.1]:80", "[::ffff:127.0.0.1]:80", "[::ffff:7f00:1]:80",
        "[::0.0.0.01]:80",
    ]:
        assert await launch(grant) == b"", grant
    for grant in ["127.0.0.1:1", "[::1]:65535", "[0:0:0:0:0:0:0:1]:8080", "[::0.0.0.1]:80"]:
        assert (await launch(grant)).startswith(b"Usage:"), grant
    grant = "127.0.0.1:80"
    assert await launch(grant, "named") == b""
    for name in ["127.0.0.1", "127.1", "0x7f000001", "[::1]", "a..b", "-a", "a-", "a_1",
                 "x" * 64, ".".join(["x" * 63] * 4)]:
        assert await launch(grant, "named", ALUNAN_RESOLVE=f"{name}:80") == b"", name
    for invalid in [grant + ",", "," + grant, grant + ",localhost:80", ",".join([grant] * 9)]:
        assert await launch(invalid, "named", ALUNAN_RESOLVE="localhost:80") == b""
    pair = grant + ",[::1]:80"
    assert await launch(pair, ALUNAN_RESOLVE="localhost:80") == b""
    assert (await launch(pair, "named", ALUNAN_RESOLVE="localhost:80")).startswith(b"Usage: named ")
    print("numeric and named TCP destination grants checked before entry", flush=True)


async def main():
    await reject_invalid_arguments()
    if len(sys.argv) == 1:
        with tempfile.TemporaryDirectory() as work:
            server = Path(work) / "server"
            failing_close = Path(work) / "client"
            await asyncio.to_thread(build_test_binary, server, "server", "shutdown.c")
            await asyncio.to_thread(build_test_binary, failing_close, "client", "client-close.c")
            await shutdown_faults(server)
            await independent_server(failing_close)
            await client_protocol_errors(failing_close)
    else:
        if len(sys.argv) >= 3:
            await shutdown_faults(sys.argv[2])
        failing_close = sys.argv[3] if len(sys.argv) >= 4 else None
        await independent_server(failing_close)
        await client_protocol_errors(failing_close)
    await blocked_diagnostic()
    await client_pipe_backpressure()
    await asyncio.wait_for(descriptor_pressure(), 10)
    port = unused_port()
    address = endpoint(port)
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
    with socket.socket(FAMILY) as probe:
        probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        probe.bind((HOST, port))


if __name__ == "__main__":
    asyncio.run(check_grants())
    for FAMILY, HOST in [(socket.AF_INET, "127.0.0.1"), (socket.AF_INET6, "::1")]:
        print(f"WebSocket loopback on {HOST}", flush=True)
        asyncio.run(main())
