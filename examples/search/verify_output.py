"""Run python3 -B examples/search/verify_output.py PATH_TO_SEARCH."""

import json
import os
import select
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from verify import TIMEOUT, check, compare, grant, paused_writer


def first_record(mode, path, line):
    if mode == "--color":
        return b"\x1b[35m%s\x1b[0m:\x1b[32m1\x1b[0m:%s\n" % (path, line)
    record = {"path_hex": path.hex(), "line_number": 1, "line_hex": line.hex()}
    return json.dumps(record, separators=(",", ":")).encode() + b"\n"


def check_options(binary, root):
    (root / "hit").write_bytes(b"--json --color\n")
    for pattern in ("--json", "--color", "--", "-.*"):
        data = pattern.encode()
        check(binary, root, ("--", pattern), data, (0, b"<stdin>:1:" + data + b"\n"))

    for mode in ("--json", "--color"):
        for args in [
            (mode,),
            (mode, "--"),
            (mode, ""),
            (mode, "a\nb"),
            (mode, "--json", "hit"),
            (mode, "--color", "hit"),
        ]:
            check(binary, root, args, b"hit\n", (2, b""))

        other = "--color" if mode == "--json" else "--json"
        data = other.encode() + b"\n"
        (root / mode).write_bytes(data)
        args = (mode, "--", other, mode)
        check(binary, None, args, expected=(2, b""))
        check(binary, None, args[:-1], data, (2, b""))
        record = first_record(mode, mode.encode(), other.encode())
        check(binary, root, args, expected=(0, record))
        check(binary, root, (*args, "missing"), expected=(2, record))


def check_stream(binary, root, mode):
    with subprocess.Popen(
        [binary, mode, "hit"],
        env=grant(root),
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    ) as child:
        try:
            child.stdin.write(b"hit\npartial")
            child.stdin.flush()
            record = first_record(mode, b"<stdin>", b"hit")
            received = b""
            while len(received) < len(record):
                if not select.select([child.stdout], [], [], TIMEOUT)[0]:
                    raise AssertionError(f"{mode}: no complete record before EOF")
                part = os.read(child.stdout.fileno(), len(record))
                if not part:
                    raise AssertionError(f"{mode}: output closed early")
                received += part
            output, error = child.communicate(timeout=TIMEOUT)
            compare(mode, (0, record), child.returncode, received + output + error)
        finally:
            if child.poll() is None:
                child.kill()


def check_pipe(binary, root):
    line = b"hit" + b"x" * (2 * 1024 * 1024)
    (root / "long").write_bytes(line)
    for mode in ("--json", "--color"):
        check_stream(binary, root, mode)
        command = [binary, mode, "hit", "long"]
        with paused_writer(command, grant(root)) as child:
            output, error = child.communicate(timeout=TIMEOUT)
            expected = first_record(mode, b"long", line)
            compare(f"{mode} slow reader {error!r}", (0, expected), child.returncode, output)

        with paused_writer(command, grant(root)) as child:
            child.stdout.close()
            code = child.wait(timeout=TIMEOUT)
            error = child.stderr.read()
            if code != 2 or b"write failed" not in error:
                raise AssertionError(f"{mode}: closed pipe returned {code}, {error!r}")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    binary = Path(sys.argv[1]).resolve(strict=True)
    with TemporaryDirectory() as work:
        root = Path(work).resolve()
        check_options(binary, root)
        check_pipe(binary, root)
    print("Output option and pipe checks passed.")
