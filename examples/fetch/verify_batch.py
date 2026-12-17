"""Drive the locked batch binary against one HTTP/1.1 loopback connection."""

import socket
import subprocess
import sys
import time
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from verify import (
    BASE,
    CHUNKED,
    EMPTY,
    HINTS,
    OK,
    PACKAGE,
    TARGET,
    finish,
    fixed,
    idle,
    read_prefix,
)

PATHS = (TARGET, "/second")
FULL_QUEUE = tuple(f"/{i}/".ljust(1024, "x") for i in range(8))
CLOSE = b"Connection: close\r\n"
CLOSING_HINTS = b"HTTP/1.1 103 Early Hints\r\n" + CLOSE + b"\r\n"
CLOSING_BODY = OK + CLOSE + b"Content-Length: 3\r\n\r\nend"


def check_rejections(binary):
    with socket.create_server(("127.0.0.1", 0)) as server, socket.create_server(("127.0.0.1", 0)) as denied:
        port = server.getsockname()[1]
        other = denied.getsockname()[1]
        host = f"localhost:{port}"
        grants = {"ALUNAN_RESOLVE": host, "ALUNAN_CONNECT": f"127.0.0.1:{port}"}

        def reject(method, authority, *paths, env=grants):
            result = subprocess.run([binary, method, authority, *paths], env={**BASE, **env},
                                    capture_output=True, timeout=3, check=False)
            assert result.returncode > 0 and not result.stdout, result
            idle(server)
            idle(denied)

        for key, value in grants.items():
            reject("GET", host, *PATHS, env={key: value})
        reject("GET", host, *PATHS, env=dict(grants, ALUNAN_CONNECT=f"127.0.0.1:{other}"))
        reject("GET", f"LOCALHOST:{port}", *PATHS)
        reject("HEAD", f"localhost:{other}", *PATHS)
        reject("GET", f"127.0.0.1:{port}", *PATHS)
        for method in ("issues-csv", "POST", "get"):
            reject(method, host, *PATHS)
        reject("GET", host)
        reject("HEAD", host, "/")
        reject("GET", host, *[f"/{i}" for i in range(9)])
        reject("GET", host, "/", "/" + "x" * 1024)
        for bad in ("", "relative", "//other", "/bad%", "/a#b", "/\r\nX: bad"):
            reject("GET", host, *FULL_QUEUE[:-1], bad)
        reject("HEAD", host, "/first", "/bad%zz", "/last")
    print("Invalid batches and denied grants opened no connections.")


def read_requests(peer, method, host, paths):
    expected = b""
    for i, path in enumerate(paths):
        expected += f"{method} {path} HTTP/1.1\r\nHost: {host}\r\n".encode()
        if i == len(paths) - 1:
            expected += CLOSE
        expected += b"\r\n"
    received = b""
    while len(received) < len(expected):
        block = peer.recv(4096)
        assert block, ("incomplete request queue", received)
        received += block
        assert expected.startswith(received), received


@contextmanager
def exchange(binary, method="GET", paths=PATHS):
    with socket.create_server(("127.0.0.1", 0)) as server:
        server.settimeout(3)
        port = server.getsockname()[1]
        host = f"localhost:{port}"
        env = dict(BASE, ALUNAN_RESOLVE=host, ALUNAN_CONNECT=f"127.0.0.1:{port}")
        with subprocess.Popen([binary, method, host, *paths], env=env,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as client:
            try:
                peer, _ = server.accept()
                with peer:
                    peer.settimeout(3)
                    read_requests(peer, method, host, paths)
                    yield peer, client
                    assert client.returncode is not None
                    try:
                        assert peer.recv(1) == b"", "extra request bytes"
                    except ConnectionResetError:
                        pass
                    idle(server)
            finally:
                if client.poll() is None:
                    client.kill()


def check_adjacent(binary):
    with exchange(binary, paths=FULL_QUEUE) as (peer, client):
        peer.sendall(HINTS + fixed(b"one") + EMPTY + fixed(b"") +
                     CHUNKED + b"2\r\n\x00\xff\r\n0\r\nX-End: yes\r\n\r\n" +
                     HINTS + HINTS + fixed(b"five") + fixed(b"six") + EMPTY +
                     CLOSING_BODY)
        finish(client, b"one\x00\xff" + b"fivesixend")
    with exchange(binary) as (peer, client):
        peer.sendall(fixed(b"a") + fixed(b"b") + fixed(b"unsolicited"))
        finish(client, b"ab")
    with exchange(binary, "HEAD", ("/a", "/b", "/c")) as (peer, client):
        peer.sendall(OK + b"Content-Length: 123\r\n\r\n" + HINTS + EMPTY + CHUNKED)
        finish(client)
    with exchange(binary) as (peer, client):
        peer.sendall(fixed(b"a") + CLOSING_HINTS + fixed(b"b"))
        finish(client, b"ab")
    print("Eight queued requests, adjacent replies, HEAD and the final reply boundary passed.")


def check_streaming(binary):
    with exchange(binary, paths=("/a", "/b", "/c")) as (peer, client):
        peer.sendall(fixed(b"first")[:-2])
        read_prefix(client, b"fir")
        peer.sendall(b"st" + HINTS + OK + b"X-Pad: " + b"x" * 4096)
        read_prefix(client, b"st")
        peer.sendall(b"\r\nTransfer-Encoding: chunked\r\n\r\n6\r\nsec")
        read_prefix(client, b"sec")
        peer.sendall(b"ond\r\n0\r\nX-End: yes\r\n")
        read_prefix(client, b"ond")
        peer.sendall(b"\r\n" + OK + b"\r\nthird")
        read_prefix(client, b"third")
        peer.sendall(b"!")
        peer.shutdown(socket.SHUT_WR)
        finish(client, b"!")
    print("Fixed, chunked and close-delimited bodies streamed in order.")


def check_failures(binary):
    for response in (CLOSING_BODY, CLOSING_HINTS + HINTS + fixed(b"hidden"),
                     OK + b"\r\nhidden", b"HTTP/1.1 101 Switching Protocols\r\n\r\n",
                     b"HTTP/1.1 201 Created\r\nContent-Length: 1\r\n\r\nx",
                     OK + b"Content-Length: 1\r\nContent-Length: 2\r\n\r\nx",
                     CHUNKED + b"z\r\n"):
        with exchange(binary, paths=("/a", "/b", "/c")) as (peer, client):
            peer.sendall(fixed(b"first") + response + fixed(b"last"))
            finish(client, b"first", success=False)
    with exchange(binary, "HEAD") as (peer, client):
        peer.sendall(OK + CLOSE + b"\r\n" + EMPTY)
        finish(client, success=False)
    with exchange(binary, "HEAD") as (peer, client):
        peer.sendall(EMPTY + b"HTTP/1.1 404 Missing\r\n\r\n")
        finish(client, success=False)
    for response, prefix in ((b"", b""), (HINTS, b""), (OK + b"Content-", b""),
                             (fixed(b"abc")[:-1], b"ab"), (CHUNKED + b"3\r\nab", b"ab")):
        with exchange(binary) as (peer, client):
            peer.sendall(fixed(b"first") + response)
            peer.shutdown(socket.SHUT_WR)
            finish(client, b"first" + prefix, success=False)
    print("Early close, switch, bad status, malformed framing and truncation failed without retry.")


def check_interruptions(binary):
    with exchange(binary) as (peer, client):
        peer.sendall(fixed(b"a") + CHUNKED + b"3\r\nb")
        read_prefix(client, b"ab")
        client.terminate()
        finish(client, success=False, timeout=2)
    with exchange(binary) as (peer, client):
        start = time.monotonic()
        time.sleep(2)
        peer.sendall(fixed(b"a") + HINTS + OK + b"\r\nb")
        read_prefix(client, b"ab")
        finish(client, success=False, timeout=4.5)
        elapsed = time.monotonic() - start
        assert 4.5 <= elapsed <= 6.5, elapsed
    print("SIGTERM stopped a pending read. Both responses shared one five-second deadline.")


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as work:
        binary = Path(work) / "batch"
        subprocess.run([compiler, "build", "--locked", "--bin", "batch", "-o", binary], cwd=PACKAGE, check=True)
        check_rejections(binary)
        check_adjacent(binary)
        check_streaming(binary)
        check_failures(binary)
        check_interruptions(binary)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
