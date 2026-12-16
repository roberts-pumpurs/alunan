"""Run a compiled nested-streams.alu against three loopback sockets per worker."""
from contextlib import ExitStack
import os
import socket
import subprocess
import sys


def accept(listener):
    peer, _ = listener.accept()
    peer.settimeout(10)
    return peer


def check_reply(peer, expected):
    assert peer.recv(1) == expected
    assert peer.recv(1) == b"", "provider did not close the socket"


workers = len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else os.cpu_count()
with socket.create_server(("127.0.0.1", 0), backlog=workers) as listener:
    listener.settimeout(10)
    endpoint = "127.0.0.1:%d" % listener.getsockname()[1]
    env = dict(os.environ, ALUNAN_CONNECT=endpoint, ALUNAN_THREADS="all")
    with subprocess.Popen([sys.argv[1]], env=env) as child, ExitStack() as peers:
        try:
            # Hold every outer loan before any worker can open its inner stream.
            outer = [peers.enter_context(accept(listener)) for _ in range(workers)]
            for peer in outer:
                peer.sendall(b"ad")
                for byte in (b"b", b"c"):
                    with accept(listener) as inner:
                        inner.sendall(byte)
                        check_reply(inner, byte)
                check_reply(peer, b"d")
            assert child.wait(timeout=10) == 0
        finally:
            if child.poll() is None:
                child.kill()
            elif child.returncode:
                raise RuntimeError(f"client exited with status {child.returncode}")
print(f"{workers} workers each kept an outer reply across two nested connections")
