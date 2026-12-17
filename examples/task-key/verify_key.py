"""Run python3 -B verify_key.py PATH_TO_ALUNAN to check task key v1 against hashlib."""

import hashlib
import struct
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

CALLER = Path(__file__).resolve().parent / "tests/framing"


def frame(tag, value):
    data = value.encode()
    return struct.pack(">cQ", tag, len(data)) + data


def message_bytes(name, grant, tool, env, source, output, path, contents, dep, key, *args):
    message = (
        b"alunan.task-key\x01"
        + frame(b"N", name)
        + frame(b"T", grant)
        + frame(b"H", tool)
        + b"".join(frame(b"A", arg) for arg in args)
        + frame(b"E", env)
        + frame(b"I", source)
        + frame(b"O", output)
    )
    if contents:
        message += frame(b"F", path) + frame(b"C", contents)
    else:
        message += frame(b"M", path)
    return message + frame(b"D", dep) + frame(b"K", key)


def cases():
    task = ["test", "alunan", "t" * 32, "MODE=", "src", "out", "src/a", "f" * 32, "check", "k" * 32]
    args = ["a", "bc"]
    yield task + args
    for replacement in (["ab", "c"], ["bc", "a"], [], [""], ["Rīga", "x" * 256]):
        yield task + replacement
    changes = ["lint", "other", "u" * 32, "MODE=x", "lib", "bin", "src/b", "g" * 32, "build", "l" * 32]
    for i, value in enumerate(changes):
        changed = task.copy()
        changed[i] = value
        yield changed + args
    yield [*task[:7], "", *task[8:], *args]


def main(compiler):
    with TemporaryDirectory(dir=CALLER) as work:
        binary = Path(work) / "framing"
        subprocess.run([compiler, "build", "--locked", "-o", binary], cwd=CALLER, check=True)
        for count, inputs in enumerate(cases(), 1):
            digest = hashlib.sha256(message_bytes(*inputs)).digest()
            for engine in ([compiler, "run", "--locked", "--"], [binary]):
                result = subprocess.run(
                    [*engine, *inputs], cwd=CALLER, input=digest, capture_output=True, timeout=30, check=False
                )
                if result.returncode or result.stdout or result.stderr:
                    raise AssertionError(f"{inputs!r} expected {digest.hex()}, got {result}")
        print(f"{count} task keys matched hashlib in both engines")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
