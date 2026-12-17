"""Interleave nested outbound scopes with one live control socket."""

import os
import select
import socket
import subprocess
import sys
from contextlib import ExitStack


def check(mode, interrupt):
    with ExitStack() as stack:
        upstream = stack.enter_context(socket.create_server(("127.0.0.1", 0)))
        upstream.settimeout(4)
        with socket.socket() as reserve:
            reserve.bind(("127.0.0.1", 0))
            address = reserve.getsockname()
        env = dict(
            os.environ,
            ALUNAN_LISTEN=f"127.0.0.1:{address[1]}",
            ALUNAN_CONNECT=f"127.0.0.1:{upstream.getsockname()[1]}",
            PARK=mode,
        )
        proc = stack.enter_context(
            subprocess.Popen([sys.argv[1]], env=env, stderr=subprocess.PIPE)
        )

        def accept():
            peer, _ = upstream.accept()
            peer.settimeout(4)
            return stack.enter_context(peer)

        def start(tag):
            peer = stack.enter_context(socket.create_connection(address, timeout=4))
            peer.sendall(tag)
            return peer, accept()

        try:
            control = accept()
            first, a = start(b"A")
            assert select.select([proc.stderr], [], [], 4)[0]
            assert proc.stderr.read(1) == b"P"
            if not interrupt:
                second, b = start(b"B")
                assert a.recv(1) == b"A"
                assert b.recv(1) == b"B"
                a.sendall(b"A1")
                inner_a = accept()
                assert inner_a.recv(1) == b"A"
                b.sendall(b"B2")
                inner_b = accept()
                assert inner_b.recv(1) == b"B"
                for peer, outer, inner, tag, tail in [
                    (first, a, inner_a, b"A", b"1"),
                    (second, b, inner_b, b"B", b"2"),
                ]:
                    inner.sendall(tag)
                    assert inner.recv(1) == b""
                    assert outer.recv(1) == tail and outer.recv(1) == b""
                    assert peer.recv(1) == tag
            proc.terminate()
            assert first.recv(1) == b"" and a.recv(1) == b""
            with control.makefile("rb") as stream:
                assert stream.read() == b"done"
            assert proc.wait(timeout=4) == 0
        finally:
            if proc.poll() is None:
                proc.kill()


for mode in ("connect", "write"):
    check(mode, False)
    check(mode, True)
    print(
        f"Pending {mode} yielded to another nested exchange and released both sockets on stop"
    )
