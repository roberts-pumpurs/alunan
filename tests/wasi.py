"""Run from the repo root with zig, wasm-tools, wasmtime and node on PATH."""
import os
import re
import select
import shutil
import socket
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

alu = Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/alunan").resolve()
sources = {
    "core": "fn main() -> Unit {}",
    "unused": """use std::io::{Stdin, Stdout, Stderr};
fn helper() -> Unit needs Stdin {
    let mut buffer = [0u8; 1];
    discard Stdin.read(&mut buffer);
}
fn main() -> Unit needs Stdin, Stdout, Stderr {}""",
    "unused-file": """use std::wasi::{WasiPreopens, WasiOpen, WasiFileRead, readPreopened};
fn unusedFile() -> Unit needs WasiPreopens, WasiOpen, WasiFileRead, Stall {
    let mut buffer = [0u8; 1];
    discard readPreopened(b"data", &mut buffer);
}
fn main() -> Unit {}""",
    "bits": Path("tests/programs/unsigned-bits.alu").read_text(),
    "decimal": Path("tests/programs/decimal.alu").read_text(),
    "product": Path("tests/programs/unsigned-product.alu").read_text(),
    "uri": Path("tests/programs/http-uri.alu").read_text(),
    "division": Path("tests/programs/unsigned-division.alu").read_text(),
    "message": Path("tests/borrowed-message.alu").read_text(),
    "bind-record": Path("tests/bind-record.alu").read_text(),
    "signed": Path("tests/programs/signed-record.alu").read_text(),
    "signed-int": Path("tests/library/signed-int.alu").read_text(),
    "record-slice": Path("tests/programs/record-slice.alu").read_text(),
    "i2c": Path("tests/library/i2c.alu").read_text(),
    "spi": Path("tests/library/spi.alu").read_text(),
    "control": Path("tests/library/control.alu").read_text(),
    "trait-values": Path("tests/programs/trait-values.alu").read_text(),
    "serial": Path("tests/library/serial.alu").read_text(),
    "wrapped-transfer": Path("tests/programs/wrapped-transfer.alu").read_text(),
    "enum-cause": Path("tests/programs/enum-cause.alu").read_text(),
    "io": Path("tests/library/wasi-io.alu").read_text(),
    "clock": Path("tests/library/clock-boundaries.alu").read_text(),
    "widths": """fn main() -> Int {
    let n = match checkedAdd(0xFFFFFFFFu64, 1u64) { Ok(x) => x, Err(_) => {return 1;}, };
    if n != 0x100000000u64 { return 2; }
    match checkedAdd(0xFFFFFFFFFFFFFFFFu64, 1u64) { Ok(_) => {return 3;}, Err(_) => {}, };
    match checkedAdd(0xFFFFFFFF, 1) { Ok(_) => 4, Err(_) => 0, }
}""",
    "codecs": Path("tests/library/codecs.alu").read_text(),
    "early": """use std::io::Stdin;
fn main() -> Int needs Stdin {
    let mut buffer = [0u8; 1];
    match Stdin.read(&mut buffer) { Ok(n) => {if n == 1 {return 0;} 1}, Err(_) => 2, }
}""",
    "line": """use std::io::*;
fn main() -> Unit needs Stdout { discard Stdout.line(b"hi"); }""",
    "diagnostic": """use std::io::*;
fn main() -> Unit needs Stderr { discard Stderr.line(b"error"); }""",
    "both": """use std::io::{Stdout, Stderr};
fn main() -> Int needs Stderr, Stdout {
    let data = [97u8; 4097];
    match Stderr.write(&data[0..data.len()]) {
        Ok(n) => {if n != 4096 {return 1;}}, Err(_) => {return 2;},
    };
    match Stdout.line(b"result") { Ok(_) => {}, Err(_) => {return 3;}, };
    match Stderr.line(b"\\x00\\xff") { Ok(_) => 0, Err(_) => 4, }
}""",
    "library-line": """use std::io::{line, Stdout};
fn main() -> Int needs Stdout, Stall {
    match line(b"hi") { Ok(_) => {}, Err(_) => {return 1;}, };
    match line(b"") { Ok(_) => 0, Err(_) => 2, }
}""",
    "streams": Path("tests/library/streams.alu").read_text(),
}
statuses = {f"status-{n}": n for n in (-1, 0, 1, 2, 255, 256)}
sources.update({name: f"fn main() -> Int {{ {n} }}" for name, n in statuses.items()})


def run(*cmd, data=b""):
    return subprocess.run(cmd, input=data, capture_output=True, timeout=30, check=True).stdout


def check_unexpected_import(tmp, target):
    # Substitute a valid stdout command at link time. A stdin command
    # allows the same stream support, but cannot acquire stdout.
    tools = tmp / target
    tools.mkdir()
    wrapper = tools / "wasm-tools"
    wrapper.write_text("""#!/bin/sh
if [ "$1 $2" = "component new" ]; then
    cp "$REPLACEMENT" "$5"
else
    exec "$REAL_TOOLS" "$@"
fi
""")
    wrapper.chmod(0o755)
    env = dict(os.environ, PATH=f"{tools}:{os.environ['PATH']}",
               REAL_TOOLS=shutil.which("wasm-tools"), REPLACEMENT=str(tmp / "line"))
    out = tmp / "early"
    previous = out.read_bytes()
    result = subprocess.run([alu, "build", "--target", target, tmp / "early.alu", "-o", out],
                            check=False, capture_output=True, env=env, timeout=30)
    assert result.returncode == 2 and b"unexpected WASI import wasi:cli/stdout@" in result.stderr, result
    assert out.read_bytes() == previous


def check_file(tmp, profile, version):
    tmp.mkdir()
    source = Path("tests/library/wasi-file.alu")
    component = tmp / "file.wasm"
    target = ["--target", f"wasm32-wasi{profile}"]
    runner = ["wasmtime", "run"]
    if profile == "p3":
        runner.extend(["-S", "p3", "-W", "component-model-more-async-builtins"])
    run(alu, "build", *target, source, "-o", component)
    wit = run("wasm-tools", "component", "wit", component).decode()
    imports = set(re.findall(r"^\s*import ([^;]+);", wit, re.MULTILINE))
    assert imports == {f"wasi:filesystem/{item}@{version}" for item in ["preopens", "types"]}, wit
    assert f"export wasi:cli/run@{version};" in wit
    effects = "WasiPreopens, WasiOpen, WasiFileRead, Stall"
    denied = tmp / "denied.alu"
    for effect in effects.split(", "):
        remaining = ", ".join(item for item in effects.split(", ") if item != effect)
        denied.write_text(source.read_text().replace(effects, remaining))
        result = subprocess.run([alu, "check", *target, denied], capture_output=True, timeout=30)
        assert result.returncode == 2 and effect.encode() in result.stderr, result
    denied.write_text(source.read_text().replace("match readPreopened(", "match WasiFileRead.load("))
    result = subprocess.run([alu, "check", *target, denied], capture_output=True, timeout=30)
    assert result.returncode == 2 and b"require readPreopened" in result.stderr, result
    root = tmp / "files"
    root.mkdir()
    data = root / "data"
    data.write_bytes(b"abcde")
    env = os.environ.copy()
    env.pop("ALUNAN_WASI_INPUT", None)
    for grant, expected in [(None, 2), ("relative", 2), (f"{root}::/foreign", 2), (str(root), 0)]:
        if grant:
            env["ALUNAN_WASI_INPUT"] = grant
        result = subprocess.run([alu, "run", *target, source], env=env, capture_output=True, timeout=30)
        assert result.returncode == expected, result
    grant = ["--dir", f"{root}::/input"]
    foreign = ["--dir", f"{root}::/other"]
    for args, expected in [(grant, 0), ([], 1), (foreign, 1), (grant + foreign, 1)]:
        result = subprocess.run([*runner, *args, component], capture_output=True, timeout=10)
        assert result.returncode == expected and not result.stderr, result
    data.unlink()
    outside = tmp / "other"
    outside.write_bytes(b"abcde")
    data.symlink_to(outside)
    result = subprocess.run([*runner, *grant, component], capture_output=True, timeout=10)
    assert result.returncode == 1 and not result.stderr, result

    if profile == "p3":
        data.unlink()
        data.write_bytes(b"abcde")
        (root / "empty").touch()
        (root / "directory").mkdir()
        (root / "large").write_bytes(b"x" * 4096 + b"y")
        run(alu, "build", *target, "tests/library/wasi-file-stream.alu", "-o", component)
        run(*runner, *grant, component)

    modules = tmp / "wasi-files"
    modules.mkdir()
    run("wasm-tools", "component", "unbundle", "--threshold", "0",
        "--module-dir", modules, component, "-o", tmp / "file-unbundled")
    script = "wasi-file.mjs" if profile == "p2" else "wasi-file-stream.mjs"
    run("node", Path("tests") / script, version, *modules.glob("*.wasm"))
    print(version, "file grants, exact imports, bounded reads and resource drops passed")


def check_tcp(tmp, profile, version):
    tmp.mkdir()
    target = ["--target", f"wasm32-wasi{profile}"]
    source = tmp / "client.alu"
    component = tmp / "client.wasm"
    fixture = Path("tests/library/wasi-tcp.alu").read_text()
    effects = "Environment, Network, TcpCreate, TcpConnect, Poll, TcpSend, TcpReceive, Stall"

    def reject(text, diagnostic, args=target):
        source.write_text(text)
        result = subprocess.run([alu, "check", *args, source], capture_output=True, timeout=30)
        assert result.returncode == 2 and diagnostic.encode() in result.stderr, result

    for effect in effects.split(", "):
        remaining = ", ".join(item for item in effects.split(", ") if item != effect)
        reject(fixture.replace(effects, remaining), effect)
    reject(fixture.replace("match exchangeLoopback(", "match TcpConnect.exchange("),
           "require exchangeLoopback")
    reject(fixture, "no binding", [])

    source.write_text(fixture.replace("fn main()", "fn unused()") + "\nfn main() -> Unit {}\n")
    run(alu, "build", *target, source, "-o", component)
    assert b"import " not in run("wasm-tools", "component", "wit", component)
    assert b"cabi_realloc" not in run("wasm-tools", "print", component)
    run(alu, "run", *target, source)

    def build(port, outcome=None, empty=False):
        text = fixture.replace("8080", str(port))
        if empty:
            text = text.replace("request.len()", "0").replace("&mut reply)", "&mut reply[0..0])")
            text = text.split("        Ok(_)")[0] + "        Ok(_) => 0, Err(_) => 1,\n    }\n}\n"
        elif outcome:
            text = text.split("        Ok(_)")[0] + outcome + "\n        Ok(_) => 1, Err(_) => 1,\n    }\n}\n"
        source.write_text(text)
        run(alu, "build", *target, source, "-o", component)

    def launch(grant, expected):
        env = os.environ.copy()
        env.pop("ALUNAN_WASI_CONNECT", None)
        if grant is not None:
            env["ALUNAN_WASI_CONNECT"] = grant
        result = subprocess.run([alu, "run", *target, source], env=env, capture_output=True, timeout=30)
        assert result.returncode == expected, result
        if expected == 2:
            assert b"ALUNAN_WASI_CONNECT" in result.stderr, result

    with socket.socket() as listener, socket.socket() as refused:
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        listener.settimeout(10)
        refused.bind(("127.0.0.1", 0))
        port, other = listener.getsockname()[1], refused.getsockname()[1]
        grant = f"127.0.0.1:{port}"
        wrong = f"127.0.0.1:{other}"
        runtime = ["wasmtime", "run"]
        if profile == "p3":
            runtime.extend(["-S", "p3", "-W", "component-model-more-async-builtins"])
        runner = [*runtime, "-S", "inherit-network"]
        build(port, "        Err(WasiTcpError.Denied) => 0,")
        for value in [None, "127.0.0.1:0", "127.0.0.1:65536",
                      f"127.0.0.2:{port}", f"127.0.0.1:0{port}", f"{grant}x", wrong]:
            launch(value, 0 if value == wrong else 2)
            args = [] if value is None else ["--env", f"ALUNAN_WASI_CONNECT={value}"]
            run(*runner, *args, component)
            assert not select.select([listener], [], [], 0)[0], value
        run(*runner, "--env", f"ALUNAN_WASI_CONNECT={grant}", "--env", "EXTRA=1", component)
        assert not select.select([listener], [], [], 0)[0]
        if profile == "p3":
            build(port, "        Err(WasiTcpError.Finish(code)) => {if code == 0 {return 0;} 1},")
            run(*runtime, "-S", "tcp=y", "--env", f"ALUNAN_WASI_CONNECT={grant}", component)
            assert not select.select([listener], [], [], 0)[0]
            build(other, "        Err(WasiTcpError.Finish(code)) => {if code == 9 {return 0;} 1},")
        else:
            build(other, """        Err(WasiTcpError.Start(code)) => {if code == 14 {return 0;} 1},
        Err(WasiTcpError.Finish(code)) => {if code == 14 {return 0;} 1},""")
        # On Darwin a bound but non-listening port can time out instead of refusing.
        refused.close()
        run(*runner, "--env", f"ALUNAN_WASI_CONNECT={wrong}", component)

        def exchange(payload, request=b"a" * 4096 + b"!"):
            with ThreadPoolExecutor(1) as pool:
                guest = pool.submit(launch, grant, 0)
                with listener.accept()[0] as peer:
                    peer.settimeout(10)
                    with peer.makefile("rb") as stream:
                        assert stream.read(len(request)) == request
                        if profile == "p3":
                            assert stream.read(1) == b""
                    peer.sendall(payload)
                    if len(payload) == 5 or not request:
                        guest.result(timeout=10)
                guest.result()

        if profile == "p3":
            build(port, empty=True)
            exchange(b"", b"")
        for prefix in [b"", b"ab"]:
            build(port, f"        Err(WasiTcpError.Eof(n)) => {{if n == {len(prefix)} {{return 0;}} 1}},")
            exchange(prefix)
        build(port)
        exchange(b"\x00\xffab*")
        plan = run(alu, "explain", "--host", *target, source)
        assert b"ALUNAN_WASI_CONNECT" in plan and b"inherit-network" in plan, plan

    wit = run("wasm-tools", "component", "wit", component).decode()
    imports = set(re.findall(r"^\s*import ([^;]+);", wit, re.MULTILINE))
    if profile == "p3":
        used = {"cli/environment", "sockets/types"}
        expected = {"get-environment", "create", "connect", "send", "receive", "run"}
    else:
        used = {"cli/environment", "sockets/network", "sockets/instance-network", "sockets/tcp",
                "sockets/tcp-create-socket", "io/poll", "io/streams", "io/error"}
        expected = {"get-environment", "instance-network", "create-tcp-socket", "start-connect",
                    "finish-connect", "subscribe", "block", "blocking-read",
                    "blocking-write-and-flush", "run"}
    assert imports == {f"wasi:{item}@{version}" for item in used}, wit
    methods = set(re.findall(r"^\s*([a-z-]+): (?:static |async )?func\(", wit, re.MULTILINE))
    assert methods == expected, wit

    def controlled(script, *args):
        modules = tmp / ("modules-" + "-".join(args))
        modules.mkdir()
        run("wasm-tools", "component", "unbundle", "--threshold", "0",
            "--module-dir", modules, component, "-o", tmp / "unbundled")
        run("node", Path("tests") / script, str(port), *args, *modules.glob("*.wasm"))

    if profile == "p2":
        controlled("wasi-tcp.mjs")
    else:
        controlled("wasi-tcp-stream.mjs", "success")
        for case, error, check in [
            ("denied", "Denied", None),
            ("create", "Create(code)", "code == 3"),
            ("refused", "Finish(code)", "code == 9"),
            ("closed", "WriteClosed", None),
            ("write", "Write", None),
            ("read", "Read(n)", "n == 2"),
            ("late", "Read(n)", "n == 5"),
            ("eof", "Eof(n)", "n == 2"),
            ("invalid", "BindingError", None),
        ]:
            result = f"{{if {check} {{return 0;}} 1}}" if check else "0"
            build(port, f"        Err(WasiTcpError.{error}) => {result},")
            controlled("wasi-tcp-stream.mjs", case)
    print(version, "loopback grants, refusal, short transfers, EOF and resource drops passed")


def verify(tmp, profile, version):
    target = f"wasm32-wasi{profile}"
    io = {"io/error", "io/streams"} if profile == "p2" else {"cli/types"}
    clocks = {"clocks/monotonic-clock", "clocks/wall-clock" if profile == "p2" else "clocks/system-clock"}
    uses = {
        "core": set(),
        "unused": set(),
        "unused-file": set(),
        "bits": set(),
        "decimal": set(),
        "product": set(),
        "uri": set(),
        "division": set(),
        "message": set(),
        "bind-record": set(),
        "signed": set(),
        "signed-int": set(),
        "record-slice": set(),
        "i2c": set(),
        "spi": set(),
        "control": set(),
        "trait-values": set(),
        "serial": set(),
        "wrapped-transfer": set(),
        "enum-cause": set(),
        "clock": clocks,
        "io": io | {"cli/stdin", "cli/stdout", "cli/stderr"},
        "widths": set(),
        "codecs": set(),
        "early": io | {"cli/stdin"},
        "line": io | {"cli/stdout"},
        "diagnostic": io | {"cli/stderr"},
        "both": io | {"cli/stdout", "cli/stderr"},
        "library-line": io | {"cli/stdout"},
        "streams": io | clocks | {"cli/stdin", "cli/stdout", "random/random"},
    }
    uses.update({name: set() for name in statuses})
    memory_pages = {}
    for name, source in sources.items():
        src = tmp / f"{name}.alu"
        src.write_text(source)
        component = tmp / name
        run(alu, "build", "--target", target, src, "-o", component)
        wit = run("wasm-tools", "component", "wit", component).decode()
        assert f"export wasi:cli/run@{version};" in wit
        imports = set(re.findall(r"^\s*import ([^;]+);", wit, re.MULTILINE))
        assert imports == {f"wasi:{item}@{version}" for item in uses[name]}, wit
        if name in {"core", "unused", "unused-file"}:
            wat = run("wasm-tools", "print", component)
            assert b'export "cabi_realloc"' not in wat
            memory_pages[name] = re.findall(rb"\(memory \(;0;\) (\d+)\)", wat)
            targets = [["--target", target]]
            if name != "unused-file":
                targets.append([])
            for args in targets:
                plan = run(alu, "explain", "--host", src, *args)
                assert b"provider " not in plan and b"binding " not in plan, plan
        cmd = [alu, "run", "--target", target, src]
        if name in statuses:
            result = subprocess.run(cmd, check=False, capture_output=True, timeout=30)
            assert result.returncode == (0 if statuses[name] == 0 else 1), result
            assert not result.stdout and not result.stderr, result
        elif name in {"clock", "io"}:
            # Supply controlled failures through the compiled adapter.
            modules = tmp / f"{profile}-{name}"
            modules.mkdir()
            run("wasm-tools", "component", "unbundle", "--threshold", "0",
                "--module-dir", modules, component, "-o", tmp / "unbundled")
            script = "wasi-clocks.mjs" if name == "clock" else "wasi-io.mjs"
            run("node", Path("tests") / script, version, *modules.glob("*.wasm"))
        elif name == "early":
            assert run(*cmd, data=b"skip" * 8192) == b""
        elif name == "line":
            assert run(*cmd) == b"hi\n"
        elif name in {"diagnostic", "both"}:
            result = subprocess.run(cmd, check=False, capture_output=True, timeout=30)
            assert result.returncode == 0, result
            assert result.stdout == (b"" if name == "diagnostic" else b"result\n"), result
            expected = b"error\n" if name == "diagnostic" else b"a" * 4096 + b"\x00\xff\n"
            assert result.stderr == expected, result
        elif name == "library-line":
            assert run(*cmd) == b"hi\n\n"
        elif name == "streams":
            for data in [b"", b"\x00", bytes(range(256)) * 4096 + b"\xff"]:
                assert run(*cmd, data=data) == data
        else:
            assert run(*cmd) == b""
    assert memory_pages["core"] and memory_pages["core"] == memory_pages["unused"] == memory_pages["unused-file"], memory_pages
    caller = Path("examples/handshake-digest/tests/caller")
    digest = tmp / "digest"
    args = ["--target", target, "--locked"]
    subprocess.run([alu, "build", *args, "-o", digest], cwd=caller, check=True, timeout=60)
    wit = run("wasm-tools", "component", "wit", digest).decode()
    assert not re.search(r"^\s*import ", wit, re.MULTILINE), wit
    subprocess.run([alu, "run", *args], cwd=caller, check=True, timeout=60)
    check_unexpected_import(tmp, target)
    print(target, "imports, link rejection, core codecs, early exit, binary streams, transfer failures, clocks and entropy passed")


with tempfile.TemporaryDirectory() as work:
    check_tcp(Path(work) / "tcp-p3", "p3", "0.3.3")
    check_tcp(Path(work) / "tcp-p2", "p2", "0.2.12")
    check_file(Path(work) / "files-p2", "p2", "0.2.12")
    check_file(Path(work) / "files-p3", "p3", "0.3.3")
    verify(Path(work), "p2", "0.2.12")
    verify(Path(work), "p3", "0.3.3")
