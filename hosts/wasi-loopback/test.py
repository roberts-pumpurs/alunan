"""Run from the repo root after building the host and compiler."""
import os
import select
import socket
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

alu = Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/alunan").resolve()
host = Path(__file__).parent / "target/debug/alunan-wasi-loopback"
fixture = Path("tests/library/wasi-tcp.alu").read_text()
grant = "ALUNAN_WASI_CONNECT"


def run(*cmd):
    return subprocess.run(cmd, check=True, stdout=subprocess.PIPE, timeout=30).stdout.decode()


def probe(tmp, profile, source, bind=False):
    # Rebuild the adapter without the environment check. The component has
    # no environment import, so only the host can enforce the grant.
    c = run(alu, "dump-c", "--target", "wasm32-wasi" + profile, source)
    c = c.replace("if (!granted_peer(port))", "if (0)")
    wit = Path(f"src/adr_0071_host_environments/wasi{profile}.wit").read_text()
    if bind:
        method = "start-connect" if profile == "p2" else "connect"
        explicit = "start-bind" if profile == "p2" else "bind"
        c = c.replace(f"tcp-socket.{method}", f"tcp-socket.{explicit}")
        c = c.replace("port, 127, 0, 0, 1,", "0, 0, 0, 0, 0,")
        wit = wit.replace(f"{method}:", f"{explicit}:").replace("bind: async func", "bind: func")
    (tmp / "probe.c").write_text(c)
    (tmp / "command.wit").write_text(wit)
    run("zig", "cc", "-target", "wasm32-freestanding", "-std=c11", "-O2", "-g0",
        "-ffreestanding", "-nostdlib", "-Wl,--no-entry", "-Wl,--export-memory",
        tmp / "probe.c", "-o", tmp / "core.wasm")
    run("wasm-tools", "component", "embed", tmp / "command.wit", tmp / "core.wasm",
        "-o", tmp / "module.wasm")
    component = tmp / ("bind.wasm" if bind else "probe.wasm")
    run("wasm-tools", "component", "new", tmp / "module.wasm", "-o", component)
    assert "wasi:cli/environment" not in run("wasm-tools", "component", "wit", component)
    return component


def launch(component, value, status=0):
    env = os.environ.copy()
    env.pop(grant, None)
    if value is not None:
        env[grant] = value
    result = subprocess.run([host, component], env=env, capture_output=True, timeout=15)
    assert result.returncode == status, (value, result)
    return result.stderr


def check(tmp, profile):
    with socket.socket() as target, socket.socket() as other:
        for listener in (target, other):
            listener.bind(("127.0.0.1", 0))
            listener.listen()
            listener.settimeout(10)
        port = target.getsockname()[1]
        allowed = f"127.0.0.1:{port}"
        wrong = f"127.0.0.1:{other.getsockname()[1]}"
        source = tmp / "client.alu"
        client = tmp / "client.wasm"
        text = fixture.replace("8080", str(port))
        source.write_text(text)
        run(alu, "build", "--target", "wasm32-wasi" + profile, source, "-o", client)

        denied = 1 if profile == "p2" else 0
        source.write_text(text.replace("Err(_) => 1,", f"""
        Err(WasiTcpError.Finish(code)) => {{if code == {denied} {{return 0;}} 1}},
        Err(_) => 1,"""))
        unchecked = probe(tmp, profile, source)
        for component in (client, unchecked):
            for value in (None, "127.0.0.1:0", "127.0.0.1:65536", f"127.0.0.1:0{port}",
                          f"127.0.0.2:{port}", f"[::1]:{port}", allowed + "x"):
                assert grant.encode() in launch(component, value, 2)
            launch(component, wrong, 1 if component == client else 0)
            assert not select.select([target, other], [], [], 0)[0]

            with ThreadPoolExecutor(1) as pool:
                guest = pool.submit(launch, component, allowed)
                with target.accept()[0] as peer:
                    peer.settimeout(10)
                    with peer.makefile("rb") as stream:
                        assert stream.read(4097) == b"a" * 4096 + b"!"
                    peer.sendall(b"\x00\xffab*")
                    guest.result()

        explicit = probe(tmp, profile, source, bind=True)
        assert b"explicit TCP bind" in launch(explicit, allowed, 2)
        assert not select.select([target, other], [], [], 0)[0]
        print(profile, "passed exchange, missing and malformed grants, host denial and explicit bind")


with tempfile.TemporaryDirectory() as work:
    for profile in ("p2", "p3"):
        check(Path(work), profile)
