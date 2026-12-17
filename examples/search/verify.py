"""Run python3 examples/search/verify.py PATH_TO_SEARCH from a Git checkout."""

import os
import select
import signal
import subprocess
import sys
import time
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

SNAPSHOT = "2969554b928b2f01bb2112f06f0926d08a897505"
RG = [
    "rg",
    "--no-config",
    "-a",
    "-F",
    "-H",
    "-n",
    "--color",
    "never",
    "--no-heading",
    "-E",
    "none",
    "-j1",
    "--",
]
TIMEOUT = 10


def grant(root):
    return {"ALUNAN_DIR_READ_SearchRoot": f"managed:{root}"}


def reference(root, pattern, *files, data=b""):
    result = subprocess.run(
        [*RG, pattern, *(files or ["-"])],
        cwd=root,
        input=data,
        capture_output=True,
        timeout=TIMEOUT,
        check=False,
    )
    if result.returncode not in (0, 1):
        raise AssertionError(f"rg failed in {root}: {result.stderr!r}")
    return result.returncode, result.stdout


def compare(case, expected, status, output):
    code, want = expected
    if status != code:
        raise AssertionError(f"{case}: expected exit {code}, got {status}")
    if output != want:
        offset = next(
            (i for i, (a, b) in enumerate(zip(output, want)) if a != b),
            min(len(output), len(want)),
        )
        raise AssertionError(
            f"{case}: byte {offset}, expected {want[offset : offset + 64]!r}, "
            f"got {output[offset : offset + 64]!r}"
        )


def check(binary, root, args, data=b"", expected=None):
    if expected is None:
        expected = reference(root, *args, data=data)
    result = subprocess.run(
        [binary, *args],
        env=grant(root) if root else {},
        input=data,
        stdout=subprocess.PIPE,
        check=False,
        timeout=TIMEOUT,
    )
    compare(
        f"{root} {args[:5]} stdin={len(data)}",
        expected,
        result.returncode,
        result.stdout,
    )
    return result.stdout


def cases(root):
    yield root, ("hit",), b""
    yield root, ("hit",), b"HIT\nhi\nt\n"
    yield root, ("-.*",), b"\n-xx\n-.* -.*\r\n\xff\0-.*\xfe"
    yield root, ("hit",), b"hit\n" + b"x" * 8187 + b"\nmiss\nhit\n"
    yield root, ("hit",), b"x" * 8191 + b"hit\n\nhit"
    (root / "z").write_bytes(b"\n" + b"x" * 8189 + b"hit\0\xff\r\nhit hit")
    (root / "-a").write_bytes(b"hit\nmiss\n")
    (root / "empty").touch()
    yield root, ("hit", "z", "empty", "-a", "z"), b""
    yield root, ("absent", "-a", "z"), b""
    for level in range(5):
        root = root / "child"
        root.mkdir()
        (root / "data").write_bytes(f"skip\nhit {level}\n".encode())
        yield root, ("hit", "data"), b""


def snapshot_groups(tree):
    tree.mkdir()
    archive = subprocess.check_output(
        ["git", "archive", SNAPSHOT],
        cwd=Path(__file__).resolve().parents[2],
        timeout=TIMEOUT,
    )
    subprocess.run(
        ["tar", "-xf", "-"], cwd=tree, input=archive, check=True, timeout=TIMEOUT
    )
    for directory, _, names in os.walk(tree):
        files = sorted(name for name in names if not name.startswith("."))
        if files:
            yield Path(directory), files


def check_contract(binary, root):
    (root / ".hidden").write_bytes(b"hit\n")
    (root / "link").symlink_to("-a")
    (root.parent / "outside").write_bytes(b"hit\n")
    (root / "-").write_bytes(b"hit\n")
    check(binary, root, ("hit", "-"), expected=(0, b"-:1:hit\n"))
    for args in [
        (),
        ("",),
        ("a\nb",),
        ("hit", ""),
        ("hit", ".hidden"),
        ("hit", "link"),
        ("hit", "../outside"),
        ("hit", str(root / "z")),
        ("hit", "child/data"),
        ("hit", "child"),
        ("hit", "missing"),
    ]:
        check(binary, root, args, b"hit\n", expected=(2, b""))
    for args in [("hit",), ("hit", "z")]:
        check(binary, None, args, b"hit\n", expected=(2, b""))
    check(binary, root, ("hit", "-a", "missing"), expected=(2, b"-a:1:hit\n"))
    directory = os.open(root, os.O_RDONLY)
    try:
        result = subprocess.run(
            [binary, "hit"],
            env=grant(root),
            stdin=directory,
            stdout=subprocess.PIPE,
            check=False,
            timeout=TIMEOUT,
        )
        compare("unreadable stdin", (2, b""), result.returncode, result.stdout)
    finally:
        os.close(directory)


@contextmanager
def paused_writer(command, env):
    with subprocess.Popen(
        command, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE
    ) as child:
        try:
            ready, _, _ = select.select([child.stdout], [], [], TIMEOUT)
            if not ready:
                raise AssertionError("no output reached the pipe")
            time.sleep(0.05)
            if child.poll() is not None:
                raise AssertionError("writer exited before the reader resumed")
            yield child
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()


def check_pipe(binary, root):
    (root / "many").write_bytes((b"hit" + b"x" * 1020 + b"\n") * 2048)
    expected = reference(root, "hit", "many")
    command = [binary, "hit", "many"]
    with paused_writer(command, grant(root)) as child:
        output, _ = child.communicate(timeout=TIMEOUT)
        compare("slow reader", expected, child.returncode, output)
    with paused_writer(command, grant(root)) as child:
        child.stdout.close()
        status = child.wait(timeout=TIMEOUT)
        if status != 2:
            raise AssertionError(f"expected exit 2 after broken pipe, got {status}")
    with paused_writer(command, grant(root)) as child:
        child.send_signal(signal.SIGINT)
        status = child.wait(timeout=TIMEOUT)
        if status not in (-signal.SIGINT, 130, 2):
            raise AssertionError(f"unexpected exit after SIGINT: {status}")


def main(binary):
    with TemporaryDirectory() as work:
        root = Path(work).resolve() / "inputs"
        root.mkdir()
        for directory, args, data in cases(root):
            check(binary, directory, args, data)
        check_contract(binary, root)
        check_pipe(binary, root)
        lines = 0
        for directory, files in snapshot_groups(root.parent / "snapshot"):
            output = check(binary, directory, ("openChecked", *files))
            lines += output.count(b"\n")
        if lines != 41:
            raise AssertionError(
                f"expected 41 matching lines in {SNAPSHOT}, got {lines}"
            )
        print(f"Search checks passed. {lines} matching lines in {SNAPSHOT}.")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(Path(sys.argv[1]).resolve(strict=True))
