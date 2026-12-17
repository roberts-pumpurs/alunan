"""Run python3 -B examples/search-regex/verify_rg.py PATH_TO_SEARCH_REGEX."""

import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "search"))
from verify import RG, TIMEOUT, check
from verify_output import first_record

REGEX_RG = [arg for arg in RG if arg != "-F"]


def compare_rg(binary, root, pattern, *files, data=b"", status=0):
    reference = subprocess.run(
        [*REGEX_RG, pattern, *(files or ["-"])],
        check=False,
        cwd=root,
        input=data,
        capture_output=True,
        timeout=TIMEOUT,
    )
    if reference.returncode != status:
        raise AssertionError(
            f"rg {pattern!r} {files}: {reference.returncode}, {reference.stderr!r}"
        )
    check(binary, root, (pattern, *files), data, (status, reference.stdout))


def check_matches(binary, root):
    compare_rg(binary, root, "^hit[0-9]+$", data=b"hit0\nmiss\nhit23")
    compare_rg(binary, root, "^hit$", data=b"hit!\nno\n", status=1)
    compare_rg(binary, root, "^$", data=b"", status=1)
    compare_rg(binary, root, "^$", data=b"first\n\nlast\n")
    compare_rg(binary, root, "(", data=b"(\n", status=2)

    scalars = "é\n🦀\n".encode() + b"\xff\nab\nx"
    for pattern in ("^.$", "^(?u:.)$", "^(?-u:.)$", r"(?-u:\xFF)"):
        compare_rg(binary, root, pattern, data=scalars)

    # Split the first match across the scanner's 8192-byte reads.
    split = b"x" * 8191 + b"hit23\n" + b"y" * 65536 + b"hit4"
    compare_rg(binary, root, "hit[0-9]+$", data=split)
    (root / "long").write_bytes(split)
    (root / "first").write_bytes(b"hit0\nmiss\nhit1 hit2\x00\xff\r")
    (root / "empty").touch()
    files = ("first", "empty", "long", "first")
    compare_rg(binary, root, "hit[0-9]+", *files)
    compare_rg(binary, root, "^none$", *files, status=1)
    compare_rg(binary, root, r"(?-u:\xFF)", *files)
    compare_rg(binary, root, "hit[0-9]+", "first", "missing", status=2)


def check_contract(binary, root):
    line = b"\xffhit2\x00\r"
    (root / "raw").write_bytes(line)
    for mode in ("--json", "--color"):
        args = (mode, "hit[0-9]")
        check(binary, root, args, line, (0, first_record(mode, b"<stdin>", line)))
        check(
            binary, root, (*args, "raw"), expected=(0, first_record(mode, b"raw", line))
        )
    check(binary, root, (r"\p{L}",), b"a\n", (2, b""))
    check(binary, root, (b"\xff",), b"\xff\n", (2, b""))
    check(binary, root, ("--", "--json"), b"--json", (0, b"<stdin>:1:--json\n"))
    check(binary, root, ("--json", "--color", "hit"), line, (2, b""))
    check(binary, None, ("hit",), line, (2, b""))
    check(binary, None, ("hit", "first"), expected=(2, b""))
    (root.parent / "outside").write_bytes(b"hit\n")
    (root / "link").symlink_to("first")
    for path in ("../outside", "link", str(root / "first")):
        check(binary, root, ("hit", path), expected=(2, b""))


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    binary = Path(sys.argv[1]).resolve(strict=True)
    with TemporaryDirectory() as work:
        root = Path(work).resolve() / "inputs"
        root.mkdir()
        check_matches(binary, root)
        check_contract(binary, root)
    print("Regex search matches rg. Output and directory grant checks passed.")
