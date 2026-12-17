"""Drive the locked native upload command against a loopback HTTP/1.1 peer."""

import os
import random
import re
import socket
import subprocess
import sys
import time
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory, TemporaryFile

from verify import BASE, EMPTY, HINTS, PACKAGE, TARGET, idle


def check_rejections(binary):
    with socket.create_server(("127.0.0.1", 0)) as server, socket.create_server(("127.0.0.1", 0)) as other:
        port = server.getsockname()[1]
        other_port = other.getsockname()[1]
        host = f"localhost:{port}"
        address = f"127.0.0.1:{port}"
        grants = dict(BASE, ALUNAN_RESOLVE=host, ALUNAN_CONNECT=address)

        def reject(*args, env=grants):
            result = subprocess.run([binary, *args], env=env, input=b"data", capture_output=True, timeout=3, check=False)
            assert result.returncode > 0 and not result.stdout, result
            idle(server)
            idle(other)

        reject(host, "/", env=dict(BASE, ALUNAN_CONNECT=address))
        reject(host, "/", env=dict(BASE, ALUNAN_RESOLVE=host))
        reject(f"other.test:{port}", "/")
        reject(f"LOCALHOST:{port}", "/")
        reject(f"localhost:{other_port}", "/")
        reject(f"localhost:{other_port}", "/", env=dict(grants, ALUNAN_CONNECT=f"127.0.0.1:{other_port}"))
        reject(host, "/", env=dict(grants, ALUNAN_CONNECT=f"127.0.0.1:{other_port}"))
        reject(host, "/", env=dict(grants, ALUNAN_CONNECT=f"127.0.0.2:{port}"))
        reject(host)
        reject(host, "/", "extra")
        for invalid in ("localhost", address, f"localhost:0{port}", f"user@{host}", f"http://{host}",
                        f"bad..name:{port}", f"localhost\r\nX: bad:{port}"):
            reject(invalid, "/", env=dict(grants, ALUNAN_RESOLVE=invalid))
        for path in ("", "relative", "//other", "http://localhost/", "/a b", "/#fragment", "/\\",
                     "/\r\nX: bad", "/é", "/%", "/?bad=%0Z"):
            reject(host, path)
    print("Invalid arguments and missing or mismatched grants opened no connection.")


@contextmanager
def exchange(binary, stdin=subprocess.PIPE, **extra):
    with socket.create_server(("127.0.0.1", 0)) as server:
        server.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 64 * 1024)
        server.settimeout(3)
        port = server.getsockname()[1]
        host = f"localhost:{port}"
        env = dict(BASE, ALUNAN_RESOLVE=host, ALUNAN_CONNECT=f"127.0.0.1:{port}", **extra)
        with subprocess.Popen([binary, host, TARGET], env=env, stdin=stdin, bufsize=0,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as client:
            try:
                peer, _ = server.accept()
                with peer, peer.makefile("rb") as wire:
                    peer.settimeout(3)
                    assert wire.readline(1024) == f"PUT {TARGET} HTTP/1.1\r\n".encode()
                    headers = [wire.readline(1024) for _ in range(3)]
                    assert sorted(headers) == sorted([
                        f"Host: {host}\r\n".encode(),
                        b"Transfer-Encoding: chunked\r\n",
                        b"Connection: close\r\n",
                    ]), headers
                    assert wire.readline(1024) == b"\r\n"
                    yield client, peer, wire
                    assert client.returncode is not None
                    if not wire.closed:
                        assert wire.read(1) == b"", "extra bytes after request"
                    idle(server)
            finally:
                if client.poll() is None:
                    client.kill()


def finish(client, *, success=False, timeout=2):
    status = client.wait(timeout=timeout)
    output, error = client.stdout.read(), client.stderr.read()
    assert not output, output[:100]
    assert status >= 0 and (status == 0) == success, (status, error)
    if success:
        assert not error, error


def read_chunks(wire, expected, *, slow=False):
    offset = 0
    pause_at = 256 * 1024
    while offset < len(expected):
        line = wire.readline(64)
        assert re.fullmatch(rb"[0-9a-fA-F]+\r\n", line), line
        size = int(line, 16)
        assert 0 < size <= len(expected) - offset, (offset, size)
        assert wire.read(size) == expected[offset:offset + size], (offset, size)
        assert wire.read(2) == b"\r\n"
        offset += size
        if slow and offset >= pause_at:
            time.sleep(0.005)
            pause_at = offset + 256 * 1024


def end_input(client, wire):
    client.stdin.close()
    assert wire.read(5) == b"0\r\n\r\n"


def check_stream(binary):
    with exchange(binary) as (client, peer, wire):
        for part in (b"\x00\xff\xe2", b"\x82", b"\xac\r\n0\r\n\r\n\x80"):
            assert client.stdin.write(part) == len(part)
            read_chunks(wire, part)
        end_input(client, wire)
        peer.sendall(b"HTTP/1.1 100 Continue\r\n\r\n" + HINTS + EMPTY[:-2])
        time.sleep(0.1)
        assert client.poll() is None, "finished before the final head"
        peer.sendall(EMPTY[-2:])
        finish(client, success=True)
    with exchange(binary) as (client, peer, wire):
        end_input(client, wire)
        peer.sendall(EMPTY)
        finish(client, success=True)
    print("Binary data arrived before EOF. Both empty and nonempty uploads ended with one zero chunk.")


def check_responses(binary):
    with socket.create_server(("127.0.0.1", 0)) as other:
        location = f"http://localhost:{other.getsockname()[1]}/other".encode()
        incomplete = (HINTS, EMPTY[:-2], b"")
        for response in (
            b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc",
            b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n",
            b"HTTP/1.1 204 No Content\r\nContent-Length: 1\r\n\r\n",
            HINTS + b"HTTP/1.1 403 Forbidden\r\nContent-Length: 3\r\n\r\nerr",
            b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /again\r\nContent-Length: 0\r\n\r\n",
            b"HTTP/1.1 308 Permanent Redirect\r\nLocation: " + location + b"\r\nContent-Length: 0\r\n\r\n",
            b"HTTP/1.1 101 Switching Protocols\r\n\r\n",
            *incomplete,
        ):
            with exchange(binary) as (client, peer, wire):
                client.stdin.write(b"once")
                read_chunks(wire, b"once")
                end_input(client, wire)
                peer.sendall(response)
                if response in incomplete:
                    peer.shutdown(socket.SHUT_WR)
                finish(client)
                idle(other)
    print("Other statuses, redirects, incomplete replies and peer EOF failed without replay.")


def check_interruptions(binary):
    with open(os.devnull, "wb") as invalid, exchange(binary, invalid) as (client, _, wire):
        finish(client)
    with exchange(binary) as (client, _, wire):
        client.stdin.write(b"partial")
        read_chunks(wire, b"partial")
        client.terminate()
        finish(client)
    with exchange(binary) as (client, peer, wire):
        end_input(client, wire)
        start = time.monotonic()
        time.sleep(2)
        peer.sendall(HINTS)
        finish(client, timeout=4.5)
        elapsed = time.monotonic() - start
        assert 4.5 <= elapsed <= 6.5, elapsed
    print("Failed and cancelled stdin sent no terminator. Interim replies did not restart the response deadline.")


def wait_for_stall(source, size):
    start = time.monotonic()
    previous = 0
    while time.monotonic() - start < 2:
        time.sleep(0.15)
        consumed = source.tell()
        if consumed == previous and 0 < consumed < size:
            return start
        previous = consumed
    raise AssertionError(("stdin did not stall", previous))


def check_backpressure(binary):
    data = random.Random(1).randbytes(16 * 1024 * 1024).replace(b"\r", b"x")
    with TemporaryFile(dir=PACKAGE, buffering=0) as source:
        source.write(data)
        for action in ("resume", "close", "cancel", "timeout"):
            source.seek(0)
            with exchange(binary, source) as (client, peer, wire):
                start = wait_for_stall(source, len(data))
                assert client.poll() is None
                if action == "resume":
                    read_chunks(wire, data, slow=True)
                    assert wire.read(5) == b"0\r\n\r\n"
                    peer.sendall(EMPTY)
                    finish(client, success=True)
                    continue
                if action == "close":
                    wire.close()
                    peer.close()
                    finish(client)
                    continue
                if action == "cancel":
                    client.terminate()
                    finish(client)
                else:
                    finish(client, timeout=6)
                    elapsed = time.monotonic() - start
                    assert 2.5 <= elapsed <= 6.5, elapsed
                partial = wire.read()
                assert partial and b"\r\n0\r\n\r\n" not in b"\r\n" + partial
    print("Slow reads preserved 16 MiB. Upload exited nonzero on peer close, cancellation and timeout.")


def check_short_writes(compiler, work):
    binary = Path(work) / "short-writes"
    source = subprocess.check_output([compiler, "dump-c", "--locked", "--bin", "upload"], cwd=PACKAGE)
    subprocess.run(["cc", "-std=c11", "-include", PACKAGE / "tests/upload-io.h",
                    "-x", "c", "-", "-o", binary], input=source, check=True)
    data = bytes(range(256))
    for extra in ({}, {"ALUNAN_TEST_FAIL_CLOSE": "1"}):
        with exchange(binary, **extra) as (client, peer, wire):
            client.stdin.write(data)
            read_chunks(wire, data)
            end_input(client, wire)
            peer.sendall(EMPTY)
            finish(client, success=not extra)
    print("Two-byte sends preserved the request. A failed TCP close overrode a valid 204.")


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as work:
        binary = Path(work) / "upload"
        subprocess.run([compiler, "build", "--locked", "--bin", "upload", "-o", binary],
                       cwd=PACKAGE, check=True, timeout=120)
        check_rejections(binary)
        check_stream(binary)
        check_responses(binary)
        check_short_writes(compiler, work)
        check_interruptions(binary)
        check_backpressure(binary)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
