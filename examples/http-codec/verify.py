"""Compare the importing Alunan caller with Python's HTTP/1.1 reader."""

import io
import select
import subprocess
import sys
from http.client import HTTPResponse
from http.server import BaseHTTPRequestHandler
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/caller"
OK = b"HTTP/1.1 200 OK\r\n"
FIXED = OK + b"Content-Length: 3\r\n\r\na\x00b"
CHUNKED = OK + b"Transfer-Encoding: chunked\r\n\r\n"
CHUNKS = b'3;tag="a;b"\r\na\x00b\r\n2\r\n\xff!\r\n0\r\nX-End: yes\r\n\r\n'
EMPTY = b"HTTP/1.1 204 No Content\r\n\r\n"


class Capture:
    def __init__(self, data):
        self.data = data

    def makefile(self, mode):
        return io.BytesIO(self.data)


class Peer(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def setup(self):
        self.rfile = io.BytesIO(b"GET / HTTP/1.1\r\nHost: example.test\r\n\r\n")
        self.wfile = io.BytesIO()

    def finish(self):
        self.wire = self.wfile.getvalue()
        super().finish()

    def do_GET(self):
        self.send_response_only(200)
        self.send_header("Content-Length", "4")
        self.end_headers()
        self.wfile.write(b"peer")


def decode(method, wire):
    with HTTPResponse(Capture(wire), method=method) as response:
        response.begin()
        payload = response.read()
        if response.length:
            raise AssertionError("incomplete reference response")
        action = "close" if response.will_close else "reuse"
        status = f"{response.status} ".encode()
        if location := response.getheader("Location"):
            status += location.strip().encode("latin1") + b" "
        return payload, status + f"{len(wire)} {action}\n".encode()


def pipeline(*messages):
    wire = payload = trace = b""
    methods = []
    for method, response in messages:
        methods.append(method)
        wire += response
        data, line = decode(method, response)
        payload += data
        trace += line
    return methods, wire, (0, payload, trace)


def cases():
    peer = Peer(None, ("127.0.0.1", 0), None)
    yield pipeline(("GET", peer.wire), ("GET", EMPTY))
    redirect = (b"HTTP/1.1 302 Found\r\nlOcAtIoN:\t/next?x=%2F,y \t\r\n"
                b"Content-Length: 0\r\n\r\n")
    head = OK + b"Content-Length: 777\r\n\r\n"
    unchanged = b"HTTP/1.1 304 Not Modified\r\nContent-Length: 12\r\n\r\n"
    yield pipeline(("HEAD", head), ("GET", CHUNKED + CHUNKS), ("GET", EMPTY),
                   ("GET", unchanged), ("GET", redirect), ("GET", FIXED))
    yield pipeline(("GET", OK + b"\r\nreads until EOF\x00"))
    yield pipeline(("GET", OK + b"Connection: close\r\nContent-Length: 0\r\n\r\n"))
    yield pipeline(("GET", OK + b"Content-Length: 8192\r\n\r\n" + bytes(range(256)) * 32))
    interim = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early Hints\r\nLink: </a>\r\n\r\n"
    wire = interim + FIXED
    yield ["GET"], wire + EMPTY, (0, b"a\x00b", f"100 103 200 {len(wire)} reuse\n".encode())
    close = OK + b"Connection: keep-alive, ClOsE\r\nContent-Length: 1\r\n\r\nx"
    yield ["GET", "GET"], close + EMPTY, (5, b"x", f"200 {len(close)} close\n".encode())
    hints = b"HTTP/1.1 103 Early Hints\r\nConnection: close\r\n\r\n" + FIXED
    yield ["GET", "GET"], hints + EMPTY, (5, b"a\x00b", f"103 200 {len(hints)} close\n".encode())
    for bad in (
        b"", OK, OK + b"X: one\n\r\n", OK + b"Bad : field\r\n\r\n",
        OK + b"Content-Length: 18446744073709551616\r\n\r\n",
        OK + b"Location: /first\r\nLocation: /last\r\n\r\n",
        OK + b"Content-Length: 1, 2\r\n\r\n",
        OK + b"Content-Length: 1\r\nContent-Length: 0\r\n\r\n",
        OK + b"Content-Length: 0\r\nTransfer-Encoding: chunked\r\n\r\n",
        OK + b"X: " + b"a" * 512 + b"\r\n\r\n",
    ):
        yield ["GET"], bad, (3, b"", b"")
    yield ["GET"], interim, (3, b"", b"100 103 ")
    yield ["GET"], FIXED[:-1], (4, b"a\x00", b"200 ")
    for tail, emitted in (
        (b"10000000000000000\r\n", b""),
        (b"1;x=" + b"y" * 512 + b"\r\na", b""),
        (b"1\r\na\r\n0\r\n", b"a"),
        (b"1\r\na\r\n0\r\nContent-Length: 1\r\n\r\n", b"a"),
        (b"3\r\nab", b"ab"),
        (b"0\n\n", b""),
    ):
        yield ["GET"], CHUNKED + tail, (4, emitted, b"200 ")


def check_streaming(binary):
    with subprocess.Popen([binary, "block", "GET"], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE) as process:
        try:
            process.stdin.write(CHUNKED + b"6\r\nabc")
            process.stdin.flush()
            if not select.select([process.stdout], [], [], 5)[0] or process.stdout.read1(3) != b"abc":
                raise AssertionError("waiting for the entire chunk before emitting data")
            tail = b"def\r\n0\r\n\r\n"
            output, trace = process.communicate(tail, timeout=5)
            raw = len(CHUNKED) + len(b"6\r\nabc") + len(tail)
            if (process.returncode, output, trace) != (0, b"def", f"200 {raw} reuse\n".encode()):
                raise AssertionError((process.returncode, output, trace))
        finally:
            if process.poll() is None:
                process.kill()


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as work:
        binary = Path(work) / "caller"
        subprocess.run([compiler, "build", "--locked", "-o", binary], cwd=CALLER, check=True)
        for count, (methods, wire, expected) in enumerate(cases(), 1):
            for mode in ("block", "byte"):
                for engine in ([compiler, "run", "--locked", "--"], [binary]):
                    result = subprocess.run([*engine, mode, *methods], input=wire, cwd=CALLER,
                                            capture_output=True, timeout=30, check=False)
                    actual = result.returncode, result.stdout, result.stderr
                    if actual != expected:
                        raise AssertionError(f"case {count}, {mode}, {engine}: {actual!r} != {expected!r}")
        check_streaming(binary)
        print(f"{count} cases passed with block and byte reads in both engines")
        print("Native caller emitted a partial chunk before the next write")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
