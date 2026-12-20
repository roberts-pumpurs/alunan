"""Run a group in two engines and wake a listener while its client is idle."""

import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent
CLI = Path(sys.argv[1]).resolve()


def run(*args, cwd=None, status=0, env=None):
    result = subprocess.run(
        args, cwd=cwd, env=env, capture_output=True, check=False, timeout=60
    )
    assert result.returncode == status, (
        result.args,
        result.returncode,
        result.stderr[-1500:],
    )
    return result.stdout


def connect(address, server):
    deadline = time.monotonic() + 5
    while True:
        try:
            return socket.create_connection(address, timeout=4)
        except ConnectionRefusedError:
            if server.poll() is not None or time.monotonic() >= deadline:
                raise
            time.sleep(0.01)


def exercise(binary, mode):
    with socket.socket() as reserve:
        reserve.bind(("127.0.0.1", 0))
        address = reserve.getsockname()
    env = {"ALUNAN_LISTEN": f"127.0.0.1:{address[1]}", "ALUNAN_THREADS": "all"}
    with subprocess.Popen([binary], env=env, stderr=subprocess.PIPE) as server:
        try:
            with connect(address, server) as peer:
                assert peer.recv(5, socket.MSG_WAITALL) == b"ready"
                if mode == "stop":
                    server.terminate()
                else:
                    if mode == "parked":
                        time.sleep(0.15)
                    peer.sendall(b"x")
                    assert peer.recv(1) == b"x"
                assert peer.recv(1) == b""
            _, err = server.communicate(timeout=6)
            assert server.returncode == (9 if mode == "stop" else 0), (
                server.returncode,
                err,
            )
            return err
        finally:
            if server.poll() is None:
                server.kill()


def verify(work):
    for folder in ("task-group", "worker-notify", "runtime"):
        shutil.copytree(
            ROOT.parent / folder, work / folder, ignore=shutil.ignore_patterns("target")
        )
    package = work / "task-group"
    caller = package / "tests/caller"
    driver = package / "tests/driver"
    binary = work / "program"
    run(CLI, "run", "--locked", cwd=caller, env={**os.environ, "PATH": ""})
    run(CLI, "build", "--locked", "-o", binary, cwd=caller)
    run(binary)
    print(
        "1,000 children, empty group, allocation refusal, cancellation, failure, drain and cleanup passed."
    )
    run(CLI, "build", "--locked", "-o", binary, cwd=driver)
    for env in ({}, {"ALUNAN_THREADS": "all"}, {"ALUNAN_LISTEN": "127.0.0.1:0"}):
        run(binary, env=env, status=2)
    for mode in ("fast", "parked", "stop"):
        assert exercise(binary, mode) == b""
    print("TCP, thread signals, timer, missing grants and termination passed.")
    source = package / "src/lib.alu"
    original = source.read_text()
    changed = original.replace("child.draining && !Children.drain(i)", "false")
    assert changed != original
    source.write_text(changed)
    run(CLI, "run", "--locked", cwd=caller, status=12)
    run(CLI, "build", "--locked", "-o", binary, cwd=caller)
    run(binary, status=12)
    source.write_text(original)
    print("Both engines caught a missing drain.")
    if "--probe" in sys.argv:
        code = run(CLI, "dump-c", "--locked", cwd=driver).decode()
        call = "int result = poll(fds, count + 1, timeout);"
        assert code.count(call) == 1
        # The extra descriptor must actually become readable during a
        # socket wait. A timeout followed by an inbox check cannot pass.
        code = code.replace(
            call,
            call
            + """
  if (result > 0 && count && (fds[count].revents & POLLIN))
    fprintf(stderr, "interrupted\\n");""",
        )
        probe = work / "probe.c"
        probe.write_text(code)
        cc = ["zig", "cc"] if sys.platform == "linux" else ["cc"]
        run(*cc, "-std=c11", probe, "-o", binary)
        assert b"interrupted\n" in exercise(binary, "parked")
        print("A worker notification interrupted a socket poll.")


with tempfile.TemporaryDirectory() as directory:
    verify(Path(directory))
