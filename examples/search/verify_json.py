"""Run python3 -B examples/search/verify_json.py PATH_TO_SEARCH."""

import errno
import json
import os
import reprlib
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from verify import TIMEOUT, cases, grant


def check(binary, root, args, data=b""):
    pattern, *files = args
    needle = os.fsencode(pattern)
    expected = []
    for name in files or ["<stdin>"]:
        source = (root / name).read_bytes() if files else data
        for number, line in enumerate(source.split(b"\n"), 1):
            if needle in line:
                expected.append(
                    {
                        "path_hex": os.fsencode(name).hex(),
                        "line_number": number,
                        "line_hex": line.hex(),
                    }
                )

    result = subprocess.run(
        [binary, "--json", *args],
        env=grant(root),
        input=data,
        capture_output=True,
        timeout=TIMEOUT,
        check=False,
    )
    case = f"{args!r} stdin={len(data)}"
    if result.returncode != (0 if expected else 1) or result.stderr:
        raise AssertionError(f"{case}: exit {result.returncode}, stderr={result.stderr!r}")
    output = result.stdout
    if b"\x1b" in output or b"\\" in output or b"\r" in output:
        raise AssertionError(f"{case}: unexpected escape or CR")
    *records, tail = output.split(b"\n")
    if tail or len(records) != len(expected):
        raise AssertionError(f"{case}: expected {len(expected)} LF-terminated records")
    for i, (record, want) in enumerate(zip(records, expected), 1):
        got = json.loads(record)
        if got != want or type(got["line_number"]) is not int:
            raise AssertionError(
                f"{case}: record {i}, expected {reprlib.repr(want)}, got {reprlib.repr(got)}"
            )


def main(binary):
    with TemporaryDirectory() as work:
        root = Path(work).resolve()
        name = 'file:"\\\n\x1b'
        (root / name).write_bytes(b"\nhit" + bytes(range(256)).replace(b"\n", b""))
        names = [name]
        invalid = os.fsdecode(b"invalid-\xff")
        try:
            (root / invalid).write_bytes(b"hit\xff\n")
        except OSError as error:
            if error.errno != errno.EILSEQ:
                raise
            print("Filesystem rejected the invalid UTF-8 filename. Skipped that case.")
        else:
            names.append(invalid)
        check(binary, root, ("hit", *names, name))
        for directory, args, data in cases(root):
            check(binary, directory, args, data)
    print("JSON search checks passed.")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(Path(sys.argv[1]).resolve(strict=True))
