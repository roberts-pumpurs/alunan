"""Run from the repo root with the Apple linker on Darwin and Zig for Linux."""

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

alu = Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/alunan").resolve()
targets = ["aarch64-unknown-linux-gnu", "x86_64-unknown-linux-gnu"]
if sys.platform == "darwin":
    targets.append("aarch64-apple-darwin")


def verify(tmp, target):
    tools = tmp / target
    tools.mkdir()
    program = tmp / "main.alu"
    output = tmp / "program"
    replacement = tmp / "replacement"
    cmd = [alu, "build", "--target", target, program, "-o"]
    compiler = tools / "zig"
    env = dict(
        os.environ, PATH=f"{tools}:{os.environ['PATH']}", REPLACEMENT=str(replacement)
    )
    if target.endswith("darwin"):
        compiler = tools / "ld"
        env["XCRUN"] = shutil.which("xcrun")
        xcrun = tools / "xcrun"
        xcrun.write_text("""#!/bin/sh
if [ "$1" = "--find" ] && [ "$2" = ld ]; then
    echo "$(dirname "$0")/ld"
else
    exec "$XCRUN" "$@"
fi
""")
        xcrun.chmod(0o755)
    compiler.write_text("""#!/bin/sh
while [ "$1" != "-o" ]; do shift; done
cp "$REPLACEMENT" "$2"
""")
    compiler.chmod(0o755)

    def reject(source, extra, error):
        program.write_text(source)
        subprocess.run([*cmd, output], check=True)
        original = output.read_bytes()
        program.write_text(extra)
        subprocess.run([*cmd, replacement], check=True)
        program.write_text(source)
        result = subprocess.run(
            [*cmd, output], env=env, capture_output=True, timeout=30, check=False
        )
        assert result.returncode == 2 and error in result.stderr, result
        assert output.read_bytes() == original

    # Both programs have the same entry signature and use the same ABI.
    stdout = "use std::io::Stdout; fn main() -> Unit needs Stdout"
    reject(
        stdout + " {}",
        stdout + ' { discard Stdout.line(b"hi"); }',
        b"unexpected native import",
    )
    direct = stdout + ', Suspend { discard Stdout.write(b"hi"); }'
    reject(direct, direct.replace(".write(", ".writeWhenReady("), b"unexpected native import poll")
    workers = """use std::thread::{Threads, parallel};
fn worker(index: usize, total: usize) -> Int needs Threads, Suspend { 0 }
fn main() -> Int needs Threads, Stall, Suspend { parallel(worker) }
"""
    for operation in ("post(index, 1)", "receiveWord(10u32)"):
        extra = workers.replace("{ 0 }", "{ discard Threads." + operation + "; 0 }")
        reject(workers, extra, b"unexpected native import")
    child = Path("tests/library/child.alu").read_text()
    for fixture in ["tool", "tool-pair"]:
        reject(child, Path(f"tests/library/{fixture}.alu").read_text(), b"unexpected native import")
    tree = Path("tests/library/tree.alu").read_text()
    reject(tree.replace("walkTree", "walkDir"), tree, b"unexpected native import")
    reject(tree, Path("tests/library/tree-read.alu").read_text(), b"unexpected native import")
    sequential = Path("tests/read-file.alu").read_text()
    positional = sequential.replace("file.read(", "file.readAt(3, ").replace(
        "ReadError>", "ReadError | Overflow>"
    )
    reject(sequential, positional, b"unexpected native import pread")
    reject(positional, sequential, b"unexpected native import read")
    copy = Path("tests/library/copy-errors.alu").read_text()
    copy = copy.replace("FsClose,", "FsSync, FsClose,").replace(
        "FsClose<Logs>", "FsSync<Logs>, FsClose<Logs>"
    )
    sync = copy.replace(
        "let output = AppendFile.close",
        "discard dest.sync(); let output = AppendFile.close",
    )
    reject(copy, sync, b"unexpected native import fsync")
    numeric = """
use std::net::{TcpStream, NetConnect, NetClose, withConnection};
fn visit(stream: &TcpStream) -> Int { 0 }
fn main() -> Int needs NetConnect, NetClose, Stall, Suspend {
    match withConnection(visit) { Ok(status) => status, Err(_) => 1, }
}
"""
    named = numeric.replace("NetConnect,", "Resolve, NetConnect,").replace(
        "withConnection", "withResolvedConnection"
    )
    reject(numeric, named, b"unexpected native import")
    checked = named.replace("withResolvedConnection", "withResolvedConnectionTo").replace(
        "To(visit)", 'To(b"echo.test:81", visit)'
    )
    reject(numeric, checked, b"unexpected native import")
    deadline = numeric.replace("NetConnect,", "NetReceive, NetConnect,").replace(
        "-> Int { 0 }",
        "-> Int needs NetReceive, Suspend { discard NetReceive.deadline(stream, 25u32); 0 }",
    )
    read = deadline.replace(
        "discard NetReceive.deadline(stream, 25u32);",
        "let mut buf = [0u8; 1]; discard NetReceive.read(stream, &mut buf);",
    )
    reject(deadline, read, b"unexpected native import recv")
    write_deadline = deadline.replace("NetReceive", "NetSend")
    write = write_deadline.replace(
        "discard NetSend.deadline(stream, 25u32);",
        'discard NetSend.write(stream, b"x");',
    )
    reject(write_deadline, write, b"unexpected native import send")

    transfer = Path("tests/library/descriptor.alu").read_text()
    reject(write, transfer, b"unexpected native import")
    reject(transfer, write, b"unexpected native import")

    # The substitute can send. Only the first binary accepts that import.
    package = tools / "peers"
    bins = package / "src/bin"
    bins.mkdir(parents=True)
    (package / "alunan.toml").write_text("[package]\nname='peers'\nversion='1.0.0'\n")
    (bins / "client.alu").write_text(write_deadline)
    (bins / "server.alu").write_text(write_deadline)
    build = [alu, "build", "--target", target]
    subprocess.run(build, cwd=package, check=True)
    dest = package / "target" / target / "peers"
    outputs = [dest / "client", dest / "server"]
    originals = {path: path.read_bytes() for path in outputs}
    (bins / "client.alu").write_text(write)
    result = subprocess.run(
        [*build, "--locked"], cwd=package, env=env, capture_output=True, timeout=30
    )
    assert result.returncode == 2 and b"unexpected native import send" in result.stderr, result
    assert {path: path.read_bytes() for path in dest.iterdir()} == originals, result.stderr
    assert b"built " not in result.stderr, result.stderr
    (bins / "server.alu").write_text(write)
    subprocess.run([*build, "--locked"], cwd=package, env=env, check=True)
    assert all(path.read_bytes() == replacement.read_bytes() for path in outputs)
    print(target, "unexpected imports rejected, previous executables preserved")


with tempfile.TemporaryDirectory() as work:
    for target in targets:
        verify(Path(work), target)
