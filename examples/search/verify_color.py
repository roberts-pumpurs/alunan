"""Run python3 -B examples/search/verify_color.py PATH_TO_SEARCH."""

import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from verify import check


def check_output(binary, root, rows, *files, data=b""):
    args = ("hit", *files)
    status = 0 if rows else 1
    plain = b"".join(b"%s:%d:%s\n" % row for row in rows)
    color = b"".join(
        b"\x1b[35m%s\x1b[0m:\x1b[32m%d\x1b[0m:%s\n" % row for row in rows
    )
    check(binary, root, args, data, expected=(status, plain))
    check(binary, root, ("--color", *args), data, expected=(status, color))


def main(binary):
    with TemporaryDirectory() as work:
        root = Path(work).resolve()
        check_output(binary, root, [], data=b"\nmiss\n\n")
        raw = b"\xff\0hit:\x1b[32mhit\x1b[0m\r"
        long_line = b"x" * 8191 + b"hit" + b"y" * 65536
        check_output(
            binary,
            root,
            [(b"<stdin>", 1, raw), (b"<stdin>", 12, long_line)],
            data=raw + b"\n" * 11 + long_line,
        )
        (root / "a:b").write_bytes(b"\nhit\nmiss\nhit again")
        (root / "empty").touch()
        (root / "--color").write_bytes(b"hit\n")
        check_output(
            binary,
            root,
            [(b"a:b", 2, b"hit"), (b"a:b", 4, b"hit again"), (b"--color", 1, b"hit")],
            "a:b",
            "empty",
            "--color",
        )
    print("Search color checks passed.")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(Path(sys.argv[1]).resolve(strict=True))
