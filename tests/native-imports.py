"""Run from the repo root with Clang on Darwin and Zig for Linux."""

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
        compiler = tools / "clang"
        env["XCRUN"] = shutil.which("xcrun")
        xcrun = tools / "xcrun"
        xcrun.write_text("""#!/bin/sh
if [ "$1" = "--find" ] && [ "$2" = clang ]; then
    echo "$(dirname "$0")/clang"
else
    exec "$XCRUN" "$@"
fi
""")
        xcrun.chmod(0o755)
    compiler.write_text("""#!/bin/sh
if [ "$1" != cc ]; then cat >/dev/null; fi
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
    print(target, "unexpected stdout, fsync, resolver, recv and send imports rejected, previous executable preserved")


with tempfile.TemporaryDirectory() as work:
    for target in targets:
        verify(Path(work), target)
