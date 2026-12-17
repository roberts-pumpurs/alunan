"""Cross-check the reviewed WebSocket fixture with the native socket provider."""

import os
import socket
import subprocess
import time
from pathlib import Path


def connect(server, address):
    for _ in range(150):
        assert server.poll() is None, server.returncode
        try:
            return socket.create_connection(address, timeout=3)
        except ConnectionRefusedError:
            time.sleep(0.02)
    raise TimeoutError("native replay server startup")


def exchange(binary, phases, run):
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        host, port = probe.getsockname()
    env = {
        k: v for k, v in os.environ.items() if not k.startswith(("ALUNAN_", "TEST_"))
    }
    env.update(
        ALUNAN_THREADS="all",
        ALUNAN_LISTEN=f"{host}:{port}",
        TEST_READ=str(run["schedule"]["read"]),
        TEST_WRITE=str(run["schedule"]["write"]),
    )
    fault = run["interruption"]
    script = [(bytes(p["input"]), bytes(p["output"])) for p in phases]
    signal_wait = False
    if fault:
        index, cause, after = fault["phase"], fault["stop"], fault["after"]
        signal_wait = cause == "cancelWait"
        writing = cause in ("cancelWrite", "timeoutWrite", "writeZero")
        if not signal_wait:
            env["TEST_SEND_FAULT" if writing else "TEST_RECV_FAULT"] = cause
            preceding = sum(len(pair[int(writing)]) for pair in script[:index])
            env["TEST_AFTER"] = str(preceding + after)
        incoming, outgoing = script[index]
        if writing:
            outgoing = outgoing[:after]
        else:
            incoming = incoming[:after]
            outgoing = bytes(
                next(
                    f["reply"]
                    for f in phases[index]["interruptions"]
                    if f["stop"] == cause and f["after"] == after
                )
            )
        script[index:] = [(incoming, outgoing)]
    with subprocess.Popen([binary], env=env, stdout=subprocess.PIPE) as server:
        try:
            with connect(server, (host, port)) as peer, peer.makefile("rb") as reader:
                for i, (incoming, expected) in enumerate(script):
                    if signal_wait and i == len(script) - 1:
                        server.terminate()
                    else:
                        peer.sendall(incoming)
                    actual = reader.read(len(expected))
                    assert actual == expected, (fault, i, actual, expected)
                assert reader.read(1) == b"", fault
            if not signal_wait:
                server.terminate()
            assert server.wait(timeout=4) == 0
            assert server.stdout.read() == (
                b"!" if fault and not signal_wait else b""
            ), fault
        finally:
            if server.poll() is None:
                server.kill()


def compare_native(work, source, cases):
    header = Path(__file__).parent / "library/stream-replay.c"
    binary = work / "native-server"
    subprocess.run(
        ["cc", "-std=c11", "-O1", "-include", header, "-x", "c", "-", "-o", binary],
        input=source,
        text=True,
        check=True,
    )
    count = 0
    for phases, runs in cases:
        for run in runs:
            exchange(binary, phases, run)
            count += 1
    print(f"Native TCP provider matched {count} replay cases through EOF")
