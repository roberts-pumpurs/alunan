"""Use a real TCP peer to check the work, QUIT and socket close boundary."""

import os
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def exchange(binary, flag, ack, status, delay=0):
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        listener.settimeout(4)
        endpoint = f"127.0.0.1:{listener.getsockname()[1]}"
        env = {"ALUNAN_THREADS": "all", "ALUNAN_CONNECT": endpoint}
        with subprocess.Popen(
            [binary], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE
        ) as proc:
            try:
                peer, _ = listener.accept()
                with peer:
                    peer.settimeout(4)
                    assert peer.recv(12, socket.MSG_WAITALL) == b"GET enabled\n"
                    time.sleep(delay)
                    peer.sendall(flag)
                    assert peer.recv(5, socket.MSG_WAITALL) == b"QUIT\n"
                    if ack:
                        peer.sendall(ack)
                    assert peer.recv(1) == b""
                out, err = proc.communicate(timeout=6)
                assert (proc.returncode, err) == (status, b""), (proc.returncode, err)
                expected = b"enabled\n" if flag == b"1" else b"disabled\n"
                workers = (
                    len(os.sched_getaffinity(0))
                    if hasattr(os, "sched_getaffinity")
                    else os.cpu_count()
                )
                assert out == (b"" if status else expected * (workers - 1)), out
            finally:
                if proc.poll() is None:
                    proc.kill()


with tempfile.TemporaryDirectory() as work:
    package = Path(__file__).resolve().parent
    binary = Path(work) / "broadcast"
    subprocess.run(
        [Path(sys.argv[1]).resolve(), "build", "--locked", "-o", binary],
        cwd=package,
        check=True,
    )
    for env in ({}, {"ALUNAN_THREADS": "all"}, {"ALUNAN_CONNECT": "127.0.0.1:1"}):
        result = subprocess.run(
            [binary], env=env, check=False, capture_output=True, timeout=5
        )
        assert result.returncode == 2 and not result.stdout, result
    for _ in range(5):
        exchange(binary, b"1", b"+", 0)
    exchange(binary, b"0", b"+", 0, 0.15)
    exchange(binary, b"?", b"+", 4)
    exchange(binary, b"1", b"-", 5)
    exchange(binary, b"?", b"-", 6)
    exchange(binary, b"1", None, 5)
    print("Flag broadcast, grants, QUIT, timeout, work and cleanup failures passed.")

    # Keep the actual close, then report an I/O failure to the scope.
    if "--faults" in sys.argv:
        code = subprocess.check_output(
            [Path(sys.argv[1]).resolve(), "dump-c", "--locked"], cwd=package, text=True
        )
        assert code.count("return close(fd);") == 1
        source = Path(work) / "close.c"
        source.write_text(
            code.replace("return close(fd);", "close(fd); errno = EIO; return -1;")
        )
        cc = ["zig", "cc"] if sys.platform == "linux" else ["cc"]
        subprocess.run([*cc, "-std=c11", source, "-o", binary], check=True)
        for flag, ack, status in [
            (b"1", b"+", 10),
            (b"?", b"+", 11),
            (b"1", b"-", 12),
            (b"?", b"-", 13),
        ]:
            exchange(binary, flag, ack, status)
        print("Socket close failure preserved all four session outcomes.")
