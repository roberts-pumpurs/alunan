"""Run python3 -B verify.py /absolute/path/to/alunan."""

import os
import shutil
import struct
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/caller"
CONFIG = PACKAGE.parent / "task-config"
TASKS = (CONFIG / "tasks.toml").read_bytes()
COMMANDS = {
    "check": ["check", "--locked"],
    "format": ["fmt", "--check"],
    "lint": ["lint", "--locked"],
    "test": ["test", "--locked"],
}


def record(status, out, err, *, out_truncated=False, err_truncated=False):
    header = struct.pack(">B??HH", status, out_truncated, err_truncated, len(out), len(err))
    return header + out + err


def compare(binary, cwd, grants, data, names, expected, status=0):
    result = subprocess.run(
        [binary, *names], cwd=cwd, env=grants, input=data, capture_output=True, timeout=60, check=False
    )
    if result.returncode != status or result.stderr:
        raise AssertionError(
            f"{list(names)}: expected exit {status}, got {result.returncode}, {result.stderr!r}"
        )
    if result.stdout != expected:
        at = 0
        while at < min(len(result.stdout), len(expected)) and result.stdout[at] == expected[at]:
            at += 1
        raise AssertionError(
            f"{list(names)} at byte {at}: expected {expected[at:at+32]!r}, "
            f"got {result.stdout[at:at+32]!r}"
        )


def package_tasks(binary, compiler, cwd, commands, *, failure=None):
    grants = {
        "ALUNAN_TOOLS": "1",
        "ALUNAN_TOOL_alunan": compiler,
        "ALUNAN_ARGV_alunan": "all",
    }
    expected = []
    for name in commands:
        status = 1 if name == failure else 0
        direct = subprocess.run(
            [compiler, *COMMANDS[name]], cwd=cwd, env={}, stdin=subprocess.DEVNULL,
            capture_output=True, timeout=60, check=False
        )
        if direct.returncode != status:
            raise AssertionError(f"{name}: expected exit {status}, got {direct}")
        expected.append(record(status, direct.stdout, direct.stderr))
    compare(binary, cwd, grants, TASKS, commands, b"".join(expected))
    del grants["ALUNAN_ARGV_alunan"]
    for name in commands:
        compare(binary, cwd, grants, TASKS, [name], b"", status=5)


def probe_tasks(binary, probe, work):
    def observed(*args, env=()):
        out = b"".join(os.fsencode(arg) + b"\0" for arg in (probe, *args))
        err = b"".join(os.fsencode(entry) + b"\0" for entry in env)
        return record(37, out, err)

    grants = {
        "ALUNAN_TOOLS": "1",
        "ALUNAN_TOOL_alunan": probe,
        "ALUNAN_ARGV_alunan": "all",
    }
    expected = b"".join(observed(*args) for args in COMMANDS.values())
    compare(binary, work, grants, TASKS, COMMANDS, expected)

    data = b'''[tasks.empty]
tool = "Probe_x"
[tasks.literal]
args = ["two words", "", "$PRIVATE", "#", "a=b"]
tool = "Probe_x"
env = ["EMPTY=", "TITLE=a b=c", "ALUNAN_TOOL_Probe_x=/missing"]
[tasks.out]
tool = "Probe_x"
args = ["stdout"]
[tasks.err]
tool = "Probe_x"
args = ["stderr"]
'''
    grants = {
        "ALUNAN_TOOLS": "1",
        "ALUNAN_TOOL_Probe_x": probe,
        "ALUNAN_ARGV_Probe_x": "all",
        "ALUNAN_ENV_Probe_x": "all",
        "PRIVATE": "parent",
    }
    literal = observed(
        "two words", "", "$PRIVATE", "#", "a=b",
        env=["EMPTY=", "TITLE=a b=c", "ALUNAN_TOOL_Probe_x=/missing"],
    )
    out, err = b"o" * 4096, b"e" * 4096
    expected = (
        literal
        + observed()
        + record(0, out, err, out_truncated=True)
        + record(0, out, err, err_truncated=True)
    )
    compare(binary, work, grants, data, ["literal", "empty", "out", "err"], expected)

    launches = work / "launches"
    disabled = grants.copy()
    del disabled["ALUNAN_TOOLS"]
    compare(binary, work, disabled, data, ["literal"], b"", status=2)
    for key in ("ALUNAN_TOOL_Probe_x", "ALUNAN_ARGV_Probe_x", "ALUNAN_ENV_Probe_x"):
        denied = grants.copy()
        denied[key.replace("Probe_x", "probe_x")] = denied.pop(key)
        compare(binary, work, denied, data, ["literal"], b"", status=5)
    invalid = data + b'[tasks.broken]\nargs = ["no tool"]\n'
    compare(binary, work, grants, invalid, ["empty"], b"", status=3)
    if launches.read_bytes() != b"+" * (len(COMMANDS) + 4):
        raise AssertionError("unexpected number of probe launches")


def main(compiler):
    if not compiler.is_absolute():
        raise SystemExit("pass the absolute path to alunan")
    with TemporaryDirectory(dir=PACKAGE) as directory:
        work = Path(directory)
        binary = work / "run_task"
        probe = work / "native probe"
        subprocess.run(
            [compiler, "build", "--locked", "-o", binary], cwd=CALLER, check=True
        )
        subprocess.run(["cc", CALLER / "probe.c", "-o", probe], cwd=work, check=True)
        package_tasks(binary, compiler, CONFIG, COMMANDS)
        unformatted = work / "unformatted"
        unformatted.mkdir()
        for name in ("alunan.toml", "alunan.lock"):
            shutil.copyfile(CONFIG / name, unformatted / name)
        (unformatted / "src").mkdir()
        (unformatted / "src/lib.alu").write_bytes(b"pub fn   value() -> Int { 1 }\n")
        package_tasks(binary, compiler, unformatted, ["check", "format"], failure="format")
        probe_tasks(binary, probe, work)
    print("All four package tasks and the failing format check matched direct execution.")
    print("The native probe confirmed argv, environment, grant checks and capture limits.")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
