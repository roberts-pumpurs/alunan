"""Check the real worker handoff, model invariants and exported token filter."""

import os
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from lean import ALUNAN, LIB, ROOT, execute

PACKAGE = ROOT / "examples/worker-notify"
LEAN = os.environ.get("LEAN", "lean")


def check_scopes(work):
    common = """use std::thread::{Threads, parallel};
fn read() -> usize needs Threads, Suspend { Threads.receiveWord(50u32) }
"""
    outside = (
        common
        + """
fn worker(index: usize, total: usize) -> Int needs Threads, Suspend {
    if read() == 0 { return 1; }
    0
}
fn main() -> Int needs Threads, Stall, Suspend {
    if read() == 0 { return 2; }
    parallel(worker)
}
"""
    )
    blocked = (
        common
        + """
use std::net::{TcpStream, NetAccept, NetClose, withConnections};
fn visit(stream: &TcpStream) -> Unit needs Threads, Suspend { discard read(); }
fn driver() -> Int { 0 }
fn worker(index: usize, total: usize) -> Int needs Threads, NetAccept, NetClose, Stall, Suspend {
    withConnections(driver, visit)
}
fn main() -> Int needs Threads, NetAccept, NetClose, Stall, Suspend { parallel(worker) }
"""
    )
    for source, expected in [
        (outside, "require a parallel worker"),
        (blocked, "cannot block its worker on an inbox"),
    ]:
        path = work / "bad.alu"
        path.write_text(source)
        for command in ["check", "build", "run"]:
            result = subprocess.run(
                [ALUNAN, command, path], check=False, capture_output=True, timeout=15
            )
            assert result.returncode == 2 and expected in result.stderr.decode(), result


def proof(work, package, mutant=False):
    graph = execute(ALUNAN, "dump-lean", "--item", "accepts", "--locked", cwd=package)
    (work / "Subject.lean").write_text(graph)
    execute(LEAN, "-o", "Subject.olean", "Subject.lean", cwd=work)
    output = execute(
        LEAN, LIB / "WorkerNotify.lean", cwd=work, status=1 if mutant else 0
    )
    if mutant:
        assert "rfl" in output and "error" in output, output
        return
    audits = re.findall(r"depends on axioms: \[(.*)\]", output)
    assert len(audits) + output.count("does not depend on any axioms") == 9, output
    for audit in audits:
        assert set(audit.split(", ")) <= {"propext", "Classical.choice", "Quot.sound"}
    print(output)


def main(work):
    check_scopes(work)
    os.environ["LEAN_PATH"] = str(work)
    execute(LEAN, "-o", work / "Alunan.olean", "Alunan.lean", cwd=LIB)
    for folder in ("runtime", "worker-notify"):
        shutil.copytree(
            PACKAGE.parent / folder,
            work / folder,
            ignore=shutil.ignore_patterns("target"),
        )
    package = work / "worker-notify"
    caller = package / "tests/caller"
    binary = work / "receiver"
    proof(work, package)
    execute(ALUNAN, "build", "--locked", "-o", binary, cwd=caller)
    denied = subprocess.run([binary], env={}, check=False, timeout=10)
    assert denied.returncode == 2
    env = {"ALUNAN_THREADS": "all"}
    for _ in range(32):
        subprocess.run([binary], env=env, check=True, timeout=10)
    execute(ALUNAN, "build", "--locked", "-o", binary, cwd=package / "tests/burst")
    for _ in range(5):
        subprocess.run([binary], env=env, check=True, timeout=15)
    print("Five concurrent bursts passed with no missing or repeated slots.")
    source = package / "src/lib.alu"
    original = source.read_text()
    for before, after in [
        ("word == expected", "expected != 0"),
        ("cancel(tasks, reg.slot);", ""),
    ]:
        changed = original.replace(before, after)
        assert original != changed
        source.write_text(changed)
        if before == "word == expected":
            proof(work, package, mutant=True)
        execute(ALUNAN, "build", "--locked", "-o", binary, cwd=caller)
        result = subprocess.run([binary], env=env, check=False, timeout=10)
        assert result.returncode == 10, (before, result)
    print(
        "Both scope restrictions, 32 handoffs and stale-word and cancellation mutations passed."
    )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(directory))
