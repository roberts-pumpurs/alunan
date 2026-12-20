"""Run two scheduling policies against the same single-threaded TCP callback."""

import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

PACKAGE = Path(__file__).resolve().parent
CALLER = """use runtime::serve;
use std::net::{TcpStream, NetAccept, NetClose, NetReceive, NetSend, sendAll, withConnections};

fn echo(stream: &TcpStream) -> Unit needs NetReceive, NetSend, Stall, Suspend {
    discard sendAll(stream, b"ready");
    let mut buffer = [0u8; 1];
    let Ok(n) = NetReceive.read(stream, &mut buffer) else { return (); };
    discard sendAll(stream, &buffer[0..n]);
}

fn main() -> Int needs NetAccept, NetClose, NetReceive, NetSend, Stall, Suspend {
    withConnections(serve, echo)
}
"""
# Return with the callback parked on input. The scope must still close its socket.
ONCE = """use std::net::NetAccept;

pub fn serve() -> Int needs NetAccept, Stall, Suspend {
    loop {
        let Ok(active) = NetAccept.poll(1) else { return 2; };
        if active > 0 {
            NetAccept.resume(0, 64);
            return 17;
        }
    }
}
"""


def connect(address, server):
    deadline = time.monotonic() + 5
    while True:
        try:
            return socket.create_connection(address, timeout=5)
        except ConnectionRefusedError:
            if server.poll() is not None or time.monotonic() >= deadline:
                raise
            time.sleep(0.01)


def exercise(binary, once):
    with socket.socket() as reserve:
        reserve.bind(("127.0.0.1", 0))
        address = reserve.getsockname()
    env = {"ALUNAN_LISTEN": f"127.0.0.1:{address[1]}"}
    with subprocess.Popen([binary], env=env) as server:
        try:
            with connect(address, server) as first:
                assert first.recv(5, socket.MSG_WAITALL) == b"ready"
                if once:
                    assert first.recv(1) == b""
                    assert server.wait(timeout=5) == 17
                    return
                with connect(address, server) as second:
                    second.sendall(b"B")
                    assert second.recv(6, socket.MSG_WAITALL) == b"readyB"
                first.sendall(b"A")
                assert first.recv(1) == b"A"
            server.terminate()
            assert server.wait(timeout=5) == 0
        finally:
            if server.poll() is None:
                server.kill()


def streams(compiler, runtime):
    app = runtime / "tests/streams"
    source = app / "src/main.alu"
    source.parent.mkdir(parents=True)
    for name in ("src/main.alu", "alunan.toml", "alunan.lock"):
        shutil.copy(PACKAGE / "tests/streams" / name, app / name)

    def cli(*args, check=True):
        return subprocess.run([compiler, *args], cwd=app, capture_output=True,
                              text=True, check=check, timeout=60)

    report = cli("explain", "--host", "--locked").stdout
    bindings = {line.split()[1] for line in report.splitlines() if line.startswith("binding ")}
    assert bindings == {"Stdin.read", "Stdout.writeWhenReady"}, report
    binary = app / "streams"
    cli("build", "--locked", "-o", binary)
    for data, expected in [(b"", b""), (b"x", b"AB"), (b"ABA", b"ABA"), (b"xyz", b"ABBAAB")]:
        result = subprocess.run([binary], env={}, input=data, capture_output=True,
                                timeout=5, check=True)
        assert (result.stdout, result.stderr) == (expected, b""), result

    # Only the handler introduces suspension. Its caller must acknowledge it.
    original = source.read_text()
    source.write_text(original.replace("needs Stdin, Stdout, Stall, Suspend",
                                       "needs Stdin, Stdout, Stall"))
    denied = cli("check", "--locked", check=False)
    assert denied.returncode == 2 and "Suspend" in denied.stderr, denied
    print("Stream turns rotated, EOF stopped the driver, missing Suspend rejected.")


def verify(compiler, work):
    runtime = work / "runtime"
    shutil.copytree(PACKAGE / "src", runtime / "src")
    shutil.copy(PACKAGE / "alunan.toml", runtime)
    streams(compiler, runtime)
    probe = runtime / "tests/wakes"
    shutil.copytree(PACKAGE / "tests/wakes", probe, ignore=shutil.ignore_patterns("target"))
    for command in (["run", "--locked"], ["build", "--locked", "-o", work / "probe"]):
        subprocess.run([compiler, *command], cwd=probe, check=True, timeout=60)
    subprocess.run([work / "probe"], env={}, check=True, timeout=5)
    print("Self-wake, cancellation, coalescing and slot reuse passed.")
    app = work / "echo"
    (app / "src").mkdir(parents=True)
    (app / "src/main.alu").write_text(CALLER)
    (app / "alunan.toml").write_text(
        '[package]\nname = "echo"\nversion = "0.1.0"\n'
        '[dependencies]\nruntime = { path = "../runtime" }\n'
    )
    subprocess.run([compiler, "check"], cwd=app, check=True)
    binary = work / "server"
    for once in (False, True):
        if once:
            (runtime / "src/lib.alu").write_text(ONCE)
        subprocess.run([compiler, "build", "--locked", "-o", binary], cwd=app, check=True)
        exercise(binary, once)
    print("Two peers interleaved. Replacement driver returned 17 and closed a parked peer.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        verify(Path(sys.argv[1]).resolve(), Path(directory))
