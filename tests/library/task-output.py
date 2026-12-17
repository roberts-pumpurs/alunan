"""Two full pipes and a third peer share a single serve thread."""
import os
import select
import socket
import subprocess
import sys
import time
from contextlib import ExitStack


def pipe(stack):
    r, w = os.pipe()
    os.set_blocking(w, False)
    return (stack.enter_context(os.fdopen(r, "rb", buffering=0)),
            stack.enter_context(os.fdopen(w, "wb", buffering=0)))


def fill(sink):
    size = 0
    while True:
        try:
            size += os.write(sink.fileno(), bytes(4096))
        except BlockingIOError:
            return size


def connect(data):
    for _ in range(200):
        try:
            peer = stack.enter_context(socket.create_connection(address, timeout=3))
            peer.sendall(data)
            return peer
        except ConnectionRefusedError:
            time.sleep(.01)
    raise TimeoutError("no listener")


def expect(peer, data):
    while data:
        chunk = peer.recv(len(data))
        assert chunk and data.startswith(chunk), (data, chunk)
        data = data[len(chunk):]


with socket.socket() as reserve:
    reserve.bind(("127.0.0.1", 0))
    address = reserve.getsockname()

with ExitStack() as stack:
    out, stdout = pipe(stack)
    err, stderr = pipe(stack)
    env = dict(os.environ, ALUNAN_LISTEN=f"127.0.0.1:{address[1]}")
    for sink in [stdout, stderr]:
        os.set_blocking(sink.fileno(), True)
        result = subprocess.run([sys.argv[1]], stdout=stdout, stderr=stderr, env=env, timeout=3)
        assert result.returncode == 2 and os.get_blocking(sink.fileno())
        os.set_blocking(sink.fileno(), False)

    size = fill(stdout)
    assert size and fill(stderr)
    proc = subprocess.Popen([sys.argv[1]], stdout=stdout, stderr=stderr, env=env)
    try:
        first = connect(b"a12")
        expect(first, b"ready")
        second = connect(b"e34")
        expect(second, b"ready")
        expect(connect(b"b56"), b"556done")
        assert not select.select([first, second], [], [], 0)[0]

        while size:
            assert select.select([out], [], [], 3)[0]
            chunk = out.read(size)
            assert chunk and not any(chunk)
            size -= len(chunk)
        expect(first, b"112done")
        assert select.select([out], [], [], 3)[0] and out.read(1) == b"1"
        assert not select.select([second], [], [], 0)[0]

        assert fill(stdout)
        third = connect(b"a78")
        expect(third, b"ready")
        out.close()
        expect(third, b"pipe")
        proc.terminate()
        expect(second, b"334stop")
        assert second.recv(1) == b""
        assert proc.wait(timeout=3) == 0
        assert not any(os.get_blocking(f.fileno()) for f in [stdout, stderr])
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
