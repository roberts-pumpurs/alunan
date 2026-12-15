"""Replay the three first attempts, or score a new reader's files."""

import os
import shutil
import subprocess as sp
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
ALU = ROOT / "target/debug/alunan"


def verify(cmd, data=b"", status=0, out=b"", err=b""):
    result = sp.run(cmd, input=data, capture_output=True)
    actual = result.returncode, result.stdout, result.stderr
    if actual != (status, out, err):
        raise AssertionError((cmd, actual))


def score(files, work):
    guard, handler, release = [files / f"{name}.alu" for name in ("guard", "handler", "release")]
    for source in [guard, handler, release]:
        verify([ALU, "check", source])
    exe = work / "guard"
    verify([ALU, "build", guard, "-o", exe])
    for command in [[ALU, "run", guard], [exe]]:
        for size in [1, 16]:
            line = b"x" * size
            verify([*command, line], line, out=line + b"\n")
        for pattern in [b"", b"x" * 17, b"\n"]:
            verify([*command, pattern], status=2,
                   err=b"grep: expected a nonempty pattern without a newline\n")
    verify([ALU, "run", handler, "ark"], b"bark\n", 2, err=b"write failed: broken pipe\n")
    verify([ALU, "run", handler, "ark"], b"tree\n", 1)
    verify([ALU, "run", release, "valid"], status=3)
    dump = sp.check_output([ALU, "dump-c", release])
    host = (ROOT / "tests/native_host.c").read_bytes()
    exe = work / "release"
    verify(["xcrun", "clang", "-std=c11", "-fsanitize=address,undefined",
            "-fno-sanitize-recover=all", "-x", "c", "-", "-o", exe],
           b"#define main run_program\n" + dump + b"\n" + host)
    for failure, status in [("0", 3), ("1", 1)]:
        verify([exe, "8", failure, "0", "0", "1", "0"], status=status)
    print(files, "3/3 passed")


with TemporaryDirectory() as directory:
    work = Path(directory)
    os.environ["HOME"] = directory
    if sys.argv[1:]:
        for path in sys.argv[1:]:
            score(Path(path), work)
    else:
        for original, name in [("examples/grep", "guard"), ("examples/line", "handler"),
                               ("tests/programs/owned-result", "release")]:
            shutil.copyfile(ROOT / f"{original}.alu", work / f"{name}.alu")
        sp.run(["patch", "-p0", "-i", HERE / "attempts.patch"], cwd=work, check=True)
        score(work, work)
