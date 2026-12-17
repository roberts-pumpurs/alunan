"""Build the native issue fixture and compare complete TCP replies, including EOF."""

import select
import socket
import subprocess
import sys
import time
from pathlib import Path
from tempfile import TemporaryDirectory

SERVER = Path(__file__).resolve().parent / "server"
GET = b"GET /issues/6000000000000000039 HTTP/1.1\r\nHost: localhost\r\n\r\n"
POST = (b"POST /issues HTTP/1.1\r\nHost: 127.0.0.1\r\nIssue-Open: true\r\n"
        b"Content-Type: text/plain\r\nContent-Length: ")


def response(status, body):
    return (b"HTTP/1.1 " + status + b"\r\nContent-Type: application/json\r\n"
            b"Content-Length: " + str(len(body)).encode() + b"\r\n"
            b"Connection: close\r\n\r\n" + body)


SAVED = response(b"200 OK", b'{"id":6000000000000000039,"version":17,"title":"saved","open":false}')
BAD = response(b"400 Bad Request", b'{"error":"bad request"}')


def expect(peer, expected):
    with peer.makefile("rb") as stream:
        # The extra byte requires EOF even when the response length is correct.
        received = stream.read(len(expected) + 1)
    if len(received) != len(expected):
        raise AssertionError(f"expected {len(expected)} bytes, received {len(received)}")
    for offset, (actual, wanted) in enumerate(zip(received, expected)):
        if actual != wanted:
            raise AssertionError(f"response differs at byte {offset}")


def exchange(address, request, expected, *, eof=False):
    with socket.create_connection(address, timeout=4) as peer:
        peer.sendall(request)
        if eof:
            peer.shutdown(socket.SHUT_WR)
        expect(peer, expected)


def exercise(address, server):
    with socket.create_connection(address, timeout=4) as peer:
        peer.sendall(POST + b"4\r\n\r")
        assert not select.select([peer], [], [], 0.1)[0]
        peer.sendall(b"\na\x00\xc3")
        assert not select.select([peer], [], [], 0.1)[0]
        peer.sendall(b"\xa9")
        expect(peer, response(b"201 Created", b'{"id":41,"version":1,"title":"a\\u0000\xc3\xa9","open":true}'))

    exchange(address, POST + b"0\r\n\r\n",
             response(b"201 Created", b'{"id":41,"version":1,"title":"","open":true}'))
    head = (b"PUT /issues/9223372036854775807 HTTP/1.1\r\nHost: localhost\r\n"
            b'If-Match: "9223372036854775806"\r\nIssue-Open: false\r\n'
            b"Content-Type: text/plain\r\nContent-Length: 1024\r\nAuthorization: ")
    padded = head + b"x" * (4096 - len(head) - 4) + b"\r\n\r\n"
    edited = (b'{"id":9223372036854775807,"version":9223372036854775807,"title":"'
              + b"\\u0000" * 1024 + b'","open":false,"eventId":7000000000000000051}')
    exchange(address, padded + bytes(1024), response(b"200 OK", edited))
    exchange(address, b"PUT /issues/6000000000000000039 HTTP/1.1\r\nHost: localhost\r\n"
             b'If-Match: "9223372036854775806"\r\nIssue-Open: false\r\n'
             b"Authorization: Bearer fixture-only\r\nConnection: close\r\n"
             b"Content-Type: text/plain; charset=utf-8\r\nContent-Length: 4\r\n\r\nedit",
             response(b"200 OK", b'{"id":6000000000000000039,"version":9223372036854775807,'
                      b'"title":"edit","open":false,"eventId":7000000000000000051}'))
    exchange(address, GET, SAVED)
    exchange(address, b"GET /issues/0 HTTP/1.1\r\nHost: localhost\r\n\r\n", BAD)
    exchange(address, POST + b"1\r\nContent-Length: 1\r\nAuthorization: Bearer private\r\n\r\nx", BAD)
    exchange(address, POST + b"1\r\n\r\n\xff", BAD)
    exchange(address, GET[:-1], BAD, eof=True)
    exchange(address, POST + b"4\r\n\r\nabc", BAD, eof=True)

    with socket.create_connection(address, timeout=4) as stalled:
        stalled.sendall(POST + b"4\r\n\r\nabc")
        exchange(address, GET, SAVED)
        assert not select.select([stalled], [], [], 0.1)[0]
        expect(stalled, b"")

    with socket.create_connection(address, timeout=4) as pending:
        pending.sendall(b"GET /issues/")
        exchange(address, GET, SAVED)
        assert not select.select([pending], [], [], 0.1)[0]
        server.terminate()
        status = server.wait(timeout=1)
        assert status == 0, status
        expect(pending, b"")


def verify(binary):
    for grants in ({}, {"ALUNAN_LISTEN": "localhost:8080"}):
        denied = subprocess.run([binary], env=grants, capture_output=True, check=False, timeout=3)
        assert denied.returncode == 2 and not denied.stdout and not denied.stderr

    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        address = probe.getsockname()
    grant = {"ALUNAN_LISTEN": f"{address[0]}:{address[1]}"}
    with subprocess.Popen([binary], env=grant, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as server:
        try:
            deadline = time.monotonic() + 4
            while True:
                try:
                    exchange(address, GET, SAVED)
                    break
                except ConnectionRefusedError:
                    if server.poll() is not None or time.monotonic() >= deadline:
                        raise
                    time.sleep(0.02)
            exercise(address, server)
            out, err = server.communicate()
            assert not out and not err, "unexpected server output"
        finally:
            if server.poll() is None:
                server.kill()


if __name__ == "__main__":
    compiler = Path(sys.argv[1]).resolve()
    probe = subprocess.run([compiler, "check", "probes/serve-tool.alu"], cwd=SERVER.parent,
                           capture_output=True, check=False, timeout=30)
    assert probe.returncode == 2 and b"a worker cannot supervise a child process" in probe.stderr
    with TemporaryDirectory(dir=SERVER) as work:
        binary = Path(work) / "issue_server"
        subprocess.run([compiler, "build", "--locked", "-o", binary],
                       cwd=SERVER, check=True)
        verify(binary)
    print("Issue HTTP replies, EOF, denied grants, timeout and cancellation passed.")
