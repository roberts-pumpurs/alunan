"""Drive the locked native fetch command against a loopback HTTP/1.1 peer."""

import os
import select
import shutil
import socket
import subprocess
import sys
import time
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
BASE = {k: v for k, v in os.environ.items() if not k.startswith("ALUNAN_")}
TARGET = "/a%2Fb/c?first=1&next=%3f"
OK = b"HTTP/1.1 200 OK\r\n"
CHUNKED = OK + b"Transfer-Encoding: chunked\r\n\r\n"
EMPTY = b"HTTP/1.1 204 No Content\r\n\r\n"
HINTS = b"HTTP/1.1 103 Early Hints\r\nLink: </a>\r\n\r\n"


def fixed(data):
    return OK + b"Content-Length: %d\r\n\r\n" % len(data) + data


def chunk(data):
    return b"%x\r\n" % len(data) + data + b"\r\n"


def idle(listener):
    assert not select.select([listener], [], [], 0)[0], listener.getsockname()


def check_rejections(binary):
    with socket.create_server(("127.0.0.1", 0)) as server, socket.create_server(("127.0.0.1", 0)) as denied:
        port = server.getsockname()[1]
        host = f"localhost:{port}"
        grants = {"ALUNAN_RESOLVE": host, "ALUNAN_CONNECT": f"127.0.0.1:{port}"}

        def reject(*args, env=grants):
            result = subprocess.run([binary, *args], env={**BASE, **env}, capture_output=True, timeout=3, check=False)
            assert result.returncode > 0 and not result.stdout, result
            idle(server)
            idle(denied)

        for key, value in grants.items():
            reject("GET", host, "/", env={key: value})
        reject("GET", host, "/", env=dict(grants, ALUNAN_CONNECT=f"127.0.0.1:{denied.getsockname()[1]}"))
        for command in ("GET", "HEAD", "issues-csv"):
            reject(command, f"other.test:{port}", "/")
            reject(command, f"LOCALHOST:{port}", "/")
            reject(command, f"localhost:{denied.getsockname()[1]}", "/")
            reject("--follow", command, f"LOCALHOST:{port}", "/")
        reject("--follow", "POST", host, "/")
        reject("--follow", "GET", host, "//other")
        reject("--follow", "GET", host)
        reject("--follow", "GET", host, "/", "extra")
        reject("GET", host)
        reject("GET", "localhost", "/")
        reject("GET", host, "/", "extra")
        for method in ("POST", "get", "CONNECT", "GET\r\nX: bad"):
            reject(method, host, "/")
        for name in ("", "127.0.0.1", "[::1]", "1host", "a.3b", "a..b", "-a", "a-", "a_1",
                     "a.", "ü", "a" * 64, ".".join(["a" * 63] * 4), "user@localhost",
                     "localhost\r\nX: bad", "http://localhost", "https://localhost", "localhost:80"):
            reject("GET", f"{name}:{port}", "/")
        for suffix in ("", "0", "080", "65536", "-1", "+1", "80 ", "8x"):
            reject("GET", f"localhost:{suffix}", "/")
        for path in ("", "relative", "*", "//localhost", "http://localhost/", "https://localhost/", "/a#b", "/a?b#c",
                     "/a b", "/\t", "/\r\nX: bad", "/\x01", "/\x7f", "/\\", "/é", "/%", "/%a",
                     "/%gg", "/?bad=%0Z"):
            reject("GET", host, path)
        reject("HEAD", host, "//bad")
        reject("issues-csv", host, "/bad%")
    print("Invalid requests and missing or mismatched grants opened no connection")


@contextmanager
def visit(server, command, host, path):
    method = "GET" if command == "issues-csv" else command
    expected = f"{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n".encode()
    with server.accept()[0] as peer:
        peer.settimeout(3)
        request = b""
        while b"\r\n\r\n" not in request:
            block = peer.recv(4096)
            assert block and len(request) < len(expected), request
            request += block
        assert request == expected, request
        yield peer
        try:
            assert peer.recv(1) == b"", "extra request bytes"
        except ConnectionResetError:
            pass  # Cancellation can leave unread response bytes.


@contextmanager
def fetch(binary, command, host, path, connect, *, follow=False, stdout=subprocess.PIPE):
    env = dict(BASE, ALUNAN_RESOLVE=host, ALUNAN_CONNECT=connect)
    options = ["--follow"] if follow else []
    with subprocess.Popen([binary, *options, command, host, path], env=env,
                          stdout=stdout, stderr=subprocess.PIPE) as client:
        try:
            yield client
            assert client.returncode is not None
        finally:
            if client.poll() is None:
                client.kill()


@contextmanager
def exchange(binary, command="GET", path="/", *, stdout=subprocess.PIPE):
    with socket.create_server(("127.0.0.1", 0)) as server:
        server.settimeout(3)
        port = server.getsockname()[1]
        host = f"localhost:{port}"
        with (
            fetch(binary, command, host, path, f"127.0.0.1:{port}", stdout=stdout) as client,
            visit(server, command, host, path) as peer,
        ):
            yield peer, client
        idle(server)


def finish(client, expected=b"", *, success=True, timeout=3):
    output, error = client.communicate(timeout=timeout)
    if client.returncode < 0 or (client.returncode == 0) != success or output != expected:
        raise AssertionError((client.args, client.returncode, error, len(output), output[:100],
                              success, len(expected), expected[:100]))


def reply(binary, command, response, expected=b"", *, success=True, eof=False):
    with exchange(binary, command) as (peer, client):
        peer.sendall(response)
        if eof:
            peer.shutdown(socket.SHUT_WR)
        finish(client, expected, success=success)


def read_prefix(client, expected):
    received = b""
    while len(received) < len(expected):
        assert select.select([client.stdout], [], [], 2)[0], "stdout stalled before next peer write"
        data = os.read(client.stdout.fileno(), len(expected) - len(received))
        assert data, "premature EOF on stdout"
        received += data
    assert received == expected, received


def check_http(binary):
    reply(binary, "GET", fixed(b"a\x00\xff"), b"a\x00\xff")
    reply(binary, "HEAD", HINTS + OK + b"Content-Length: 777\r\n\r\n")
    for command in ("GET", "HEAD"):
        reply(binary, command, EMPTY)
        reply(binary, command, b"HTTP/1.1 404 Missing\r\nContent-Length: 3\r\n\r\nerr", success=False)
    reply(binary, "GET", b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n", success=False)
    reply(binary, "GET", b"HTTP/1.1 101 Switching Protocols\r\n\r\n", success=False)
    reply(binary, "GET", b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /other\r\n\r\n", success=False)
    reply(binary, "GET", OK + b"\r\nuntil EOF", b"until EOF", eof=True)
    reply(binary, "GET", HINTS, success=False, eof=True)
    reply(binary, "GET", fixed(b"abcdef")[:-3], b"abc", success=False, eof=True)
    reply(binary, "GET", CHUNKED + b"6\r\nabc", b"abc", success=False, eof=True)
    reply(binary, "GET", OK + b"Content-Length: 1\r\nContent-Length: 2\r\n\r\nx", success=False)
    with exchange(binary, path=TARGET) as (peer, client):
        peer.sendall(b"HTTP/1.1 100 Continue\r\n\r\n" + HINTS + CHUNKED[:22])
        assert not select.select([client.stdout], [], [], 0.05)[0]
        peer.sendall(CHUNKED[22:] + b"6\r\nabc")
        read_prefix(client, b"abc")
        peer.sendall(b"def\r\n0\r\nX-End: yes\r\n\r\n")
        finish(client, b"def")
    with socket.create_server(("127.0.0.1", 0)) as denied:
        location = f"http://localhost:{denied.getsockname()[1]}/other".encode()
        reply(binary, "GET", b"HTTP/1.1 302 Found\r\nLocation: " + location +
              b"\r\nContent-Length: 3\r\n\r\nerr", success=False)
        idle(denied)
    print("Exact requests, status handling, framing, partial chunk output and redirect denial passed")


def redirect(location, status=302, fields=""):
    head = f"HTTP/1.1 {status} Redirect\r\n{fields}LoCaTiOn:\t{location} \t\r\n"
    return head.encode() + b"Content-Length: 100\r\n\r\nignore"


def check_redirects(binary):
    with socket.create_server(("127.0.0.1", 0)) as server, socket.create_server(("127.0.0.1", 0)) as other:
        server.settimeout(3)
        port = server.getsockname()[1]
        second = other.getsockname()[1]
        host = f"localhost:{port}"
        connect = f"127.0.0.1:{port},127.0.0.1:{second}"

        def run(visits, expected=b"", *, command="GET", follow=True, success=True, authority=host):
            with fetch(binary, command, authority, visits[0][0], connect, follow=follow) as client:
                for path, response in visits:
                    with visit(server, command, authority, path) as peer:
                        peer.sendall(response)
                finish(client, expected, success=success)
            idle(server)
            idle(other)

        interim = b"HTTP/1.1 103 Early Hints\r\nLocation: /wrong\r\n\r\n"
        first = redirect("/dir/a?q=/old/", 301, "X: " + "x" * 4100 + "\r\n")
        chain = [
            ("/start", interim + first),
            ("/dir/a?q=/old/", redirect("b?q=%20")),
            ("/dir/b?q=%20", redirect(f"http://{host}/c", 303)),
            ("/c", redirect("/c?new", 307)),
            ("/c?new", redirect("end", 308)),
        ]
        run(chain + [("/end", fixed(b"final"))], b"final")
        run(chain + [("/end", redirect("/six"))], success=False)
        run(chain + [("/end", fixed(b""))], command="HEAD")
        run(chain + [("/end", fixed(b"[]"))], b"id,title\r\n", command="issues-csv")
        run([("/", EMPTY)], authority=f"LOCALHOST:{port}")
        run([("/", redirect("/bad")), ("/bad", fixed(b"[]!"))], command="issues-csv", success=False)
        run([("/", redirect("/a")), ("/a", redirect("b")), ("/b", redirect(f"http://{host}/a"))],
            success=False)
        directory = "x" * 9000 + "/"
        run([("/" + directory * i + "a", redirect(directory + "a")) for i in range(4)], success=False)
        for status in (301, 302, 303, 307, 308):
            run([("/", redirect("/next", status))], follow=False, success=False)
        for response in (b"HTTP/1.1 302 Found\r\n\r\n", redirect("/a\r\nLocation: /b"),
                         redirect("/next", 300), redirect("/next", 304)):
            run([("/", response)], success=False)
        for location in ("", "/", "/x#fragment", "/bad%", "/a b", "/\\other", "../sibling",
                         f"//{host}/x", f"https://{host}/x", f"http://user@{host}/x",
                         f"http://localhost:{second}/x", f"http://127.0.0.1:{port}/x",
                         f"http://LOCALHOST:{port}/x", f"http://localhost.:{port}/x", f"http://other.test:{port}/x"):
            run([("/", redirect(location))], success=False)
        run([("/", redirect("/next")), ("/next", redirect(f"http://localhost:{second}/x"))], success=False)
        with fetch(binary, "GET", host, "/", connect, follow=True) as client:
            with visit(server, "GET", host, "/") as peer:
                peer.sendall(redirect("/slow"))
            with visit(server, "GET", host, "/slow") as peer:
                peer.sendall(CHUNKED + b"6\r\nabc")
                read_prefix(client, b"abc")
                client.terminate()
                finish(client, success=False, timeout=2)
        idle(server)
        idle(other)
    print("Five same-origin redirects preserved each method. Loops, malformed targets and origin changes stopped.")


def check_csv(binary):
    data = (br'[{"id":7,"title":"Fix \"a,b\"","open":true},'
            br'{"open":false,"id":8,"title":"skip"},{"id":9,"open":true,"title":"R\u012bga"}]')
    rows = 'id,title\r\n7,"Fix ""a,b"""\r\n9,Rīga\r\n'.encode()
    with exchange(binary, "issues-csv") as (peer, client):
        peer.sendall(CHUNKED + chunk(data[:24]) + chunk(data[24:]) + b"0\r\n")
        assert not select.select([client.stdout], [], [], 0.1)[0], "CSV published before trailers"
        peer.sendall(b"X-End: yes\r\n\r\n")
        finish(client, rows)
    reply(binary, "issues-csv", fixed(data.ljust(16384)), rows)
    title = b'[{"id":1,"open":true,"title":"'
    reply(binary, "issues-csv", fixed(title + b"x" * 1024 + b'"}]'),
          b"id,title\r\n1," + b"x" * 1024 + b"\r\n")
    quoted = b'{"id":1,"open":true,"title":"' + br'\"' * 1024 + b'"}'
    reply(binary, "issues-csv", fixed(b"[" + b",".join([quoted] * 7) + b"]"),
          b"id,title\r\n" + (b'1,"' + b'"' * 2048 + b'"\r\n') * 7)
    for response in (EMPTY, fixed(data + b"!"), fixed(data[:-1] + b',{"open":false}]'),
                     fixed(title + b"x" * 1025 + b'"}]'), CHUNKED + chunk(data.ljust(16385)) + b"0\r\n\r\n"):
        reply(binary, "issues-csv", response, success=False)
    for response in (fixed(data + b" ")[:-1], CHUNKED + chunk(data), CHUNKED + chunk(data) + b"0\r\n"):
        reply(binary, "issues-csv", response, success=False, eof=True)
    print("CSV rows, byte limits and empty stdout on late document or framing errors passed")


def check_deadline(binary):
    with exchange(binary) as (peer, client):
        start = time.monotonic()
        time.sleep(2)
        peer.sendall(HINTS)
        time.sleep(0.5)
        peer.sendall(OK + b"\r\na")
        read_prefix(client, b"a")
        time.sleep(0.5)
        peer.sendall(b"b")
        finish(client, b"b", success=False, timeout=3.5)
        elapsed = time.monotonic() - start
        assert 4.5 <= elapsed <= 6.5, elapsed
    with exchange(binary) as (peer, client):
        peer.sendall(CHUNKED + b"6\r\nabc")
        read_prefix(client, b"abc")
        client.terminate()
        finish(client, success=False, timeout=2)
    print("The 5 second response deadline survived interim and body reads. SIGTERM stopped a pending read.")


def rss_kib(client):
    return int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(client.pid)]))


def check_nonblocking_output(binary):
    for command, expected in (("GET", b"[]"), ("issues-csv", b"id,title\r\n")):
        r, w = os.pipe()
        with os.fdopen(r, "rb") as reader, os.fdopen(w, "wb", buffering=0) as writer:
            os.set_blocking(w, False)
            filled = 0
            for block in (bytes(4096), b"x"):
                while (count := writer.write(block)) is not None:
                    filled += count
            with exchange(binary, command, stdout=writer) as (peer, client):
                writer.close()
                peer.sendall(fixed(b"[]"))
                assert not select.select([peer], [], [], 0.1)[0], "client closed on a full pipe"
                assert len(reader.read(filled)) == filled
                assert client.wait(timeout=2) == 0, client.stderr.read()
                assert reader.read() == expected
    print("Both output modes resumed after a nonblocking pipe filled.")


def check_slow_consumer(binary):
    data = bytes(range(256)) * 65536
    for cancel in (False, True):
        with exchange(binary) as (peer, client):
            before = rss_kib(client) if not cancel and shutil.which("ps") else None
            peer.sendall(OK + b"\r\n")
            peer.settimeout(0.35)
            sent = 0
            while sent < len(data):
                try:
                    n = peer.send(memoryview(data)[sent:sent + 65536])
                except TimeoutError:
                    break
                assert n > 0
                sent += n
            assert 0 < sent < len(data), "sender never experienced backpressure"
            assert select.select([client.stdout], [], [], 0)[0] and client.poll() is None
            if cancel:
                client.terminate()
                status = client.wait(timeout=2)
                assert status > 0, status
                prefix = client.stdout.read()
                assert 0 < len(prefix) < sent and data.startswith(prefix)
            else:
                if before is not None:
                    print(f"Paused stdout stalled the peer after {sent} bytes. "
                          f"Client RSS was {before} KiB before the response and {rss_kib(client)} KiB at the stall.")
                peer.shutdown(socket.SHUT_WR)
                finish(client, data[:sent])
    print("A paused consumer resumed without byte loss. SIGTERM stopped a blocked writer.")


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as work:
        binary = Path(work) / "fetch"
        subprocess.run([compiler, "build", "--locked", "--bin", "fetch", "-o", binary], cwd=PACKAGE, check=True)
        check_rejections(binary)
        check_http(binary)
        check_redirects(binary)
        check_csv(binary)
        check_deadline(binary)
        check_nonblocking_output(binary)
        check_slow_consumer(binary)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
