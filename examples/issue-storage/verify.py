"""Run python3 -B verify.py /absolute/path/to/alunan."""

import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/caller"
GRANTS = {
    "ALUNAN_TOOLS": "1",
    "ALUNAN_TOOL_issue_store": str(PACKAGE / "adapter.py"),
    "ALUNAN_ARGV_issue_store": "all",
}


def verify(binary, directory):
    def request(data, expected=b"", status=0, grants=GRANTS):
        result = subprocess.run(
            [binary], input=data, cwd=directory, env=grants, capture_output=True, check=False, timeout=30
        )
        if (result.returncode, result.stdout, result.stderr) != (status, expected, b""):
            raise AssertionError((data, status, expected, result))

    for grant in GRANTS:
        limited = GRANTS.copy()
        del limited[grant]
        request(b"create 1\nblocked", status=2 if grant == "ALUNAN_TOOLS" else 6, grants=limited)
    if list(directory.iterdir()):
        raise AssertionError("a denied request touched the database directory")

    database = directory / "issues.sqlite3"
    database.mkdir()
    request(b"create 1\nunavailable", status=5)
    database.rmdir()

    probe = binary.parent / "bad-reply"
    for reply in (
        b"v2 1 1 1 0\ntitle", b"v1 1 1 1 0\n\xff", b"v1 1 1 1 0\n" + b"x" * 2048,
    ):
        probe.write_text(f"#!/usr/bin/python3 -I\nimport sys\nsys.stdout.buffer.write({reply!r})\n")
        probe.chmod(0o700)
        request(b"fetch 1\n", status=7, grants=dict(GRANTS, ALUNAN_TOOL_issue_store=str(probe)))

    title = "Rīga 🚀 '); DROP TABLE issues; --\r\n\"\0".encode()
    full = "🚀".encode() * 256
    request(b"create 1\n" + title, b"v1 1 1 1 0\n" + title)
    request(b"fetch 1\n", b"v1 1 1 1 0\n" + title)
    request(b"create 0\n", b"v1 2 1 0 0\n")
    request(b"event 1\n", status=3)
    request(b"fetch 3\n", status=3)
    request(b"edit 3 1 0\nmissing", status=3)
    for invalid in (
        b"fetch 0\n", b"fetch 9223372036854775808\n", b"event 0\n",
        b"edit 1 0 1\n", b"edit 1 1\n", b"edit 1 1 2\n",
        b"edit 1 1 0\n\xff", b"edit 1 1 0\n" + full + b"x",
    ):
        request(invalid, status=2)
    request(b"edit 1 1 0\n" + full, b"v1 1 2 0 1\n" + full)
    request(b"edit 1 1 1\nstale", status=4)
    request(b"fetch 1\n", b"v1 1 2 0 0\n" + full)
    request(b"edit 2 1 1\n" + title, b"v1 2 2 1 2\n" + title)
    request(b"edit 1 2 1\nreopened", b"v1 1 3 1 3\nreopened")
    request(b"event 1\n", b"v1 1 2 0 1\n" + full)
    request(b"event 2\n", b"v1 2 2 1 2\n" + title)
    request(b"event 3\n", b"v1 1 3 1 3\nreopened")
    request(b"event 4\n", status=3)
    request(b"fetch 9223372036854775807\n", status=3)
    request(b"edit 9223372036854775807 9223372036854775807 1\n" + full, status=3)
    request(b"edit 1 3 1\nreopened", b"v1 1 4 1 4\nreopened")
    request(b"event 4\n", b"v1 1 4 1 4\nreopened")


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as work:
        binary = Path(work) / "caller"
        subprocess.run([compiler, "build", "--locked", "-o", binary], cwd=CALLER, check=True)
        directory = Path(work) / "private"
        directory.mkdir(mode=0o700)
        verify(binary, directory)
    print("Native caller passed grant, UTF-8, edit and event checks.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
