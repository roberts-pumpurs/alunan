"""Run python3 -B examples/search/verify_parallel.py ALUNAN RECURSIVE PARALLEL."""

import os
import re
import signal
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from verify import TIMEOUT, compare, paused_writer, tree_grants
from verify_stream import check


def run(binary, env, *args):
    return subprocess.run(
        [binary, *args],
        env=env,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=TIMEOUT,
        check=False,
    )


def reference(recursive, root, *args, status=0):
    result = run(recursive, tree_grants(root), *args)
    if result.returncode != status or (status != 2 and result.stderr):
        raise AssertionError(f"recursive {args}: {result.returncode}, {result.stderr!r}")
    return status, result.stdout


def cases(root):
    root.mkdir()
    yield ("hit",), 1
    (root / "z").write_bytes(b"hit\0\xff\r\n--color hit\nhit hit")
    (root / "a-").write_bytes(b"\nmiss\nhi\nt\nhit\n")
    (root / "a").mkdir()
    (root / "a" / ".hidden").write_bytes(
        b"x" * 8191
        + b"hit\n"
        + b"hit\n" * 15000
        + b"x" * 65536
        + b"hit\n\nhit after\n"
        + b"hit"
        + b"y" * 70000
    )
    (root / "empty").touch()
    (root / "link").symlink_to("z")
    yield ("hit",), 0
    yield ("--json", "hit"), 0
    yield ("--color", "hit"), 0
    yield ("--json", "--", "--color"), 0
    yield ("absent",), 1
    (root / ".ignore").write_bytes(b"a/\n")
    yield ("--ignore", "--json", "-g", "z", "hit"), 0
    yield ("--ignore", "-g", "a/**", "hit"), 1
    yield ("-g", "a/**", "--color", "hit"), 0
    if os.geteuid() != 0:
        (root / "z").chmod(0)
        yield ("hit",), 2
        (root / "z").chmod(0o600)


def check_inputs(recursive, parallel, root):
    env = dict(tree_grants(root), ALUNAN_THREADS="all")
    for args, status in cases(root):
        expected = reference(recursive, root, *args, status=status)
        for count in ("1", "2"):
            check(parallel, env, (count, *args), expected)

    for args in [
        (),
        ("0", "hit"),
        ("3", "hit"),
        ("x", "hit"),
        ("2",),
        ("1", ""),
        ("2", "a\nb"),
        ("1", "hit", "extra"),
        ("2", "--json", "--color", "hit"),
    ]:
        check(parallel, env, args, (2, b""))
    for count in ("1", "2"):
        for key in env:
            missing = env.copy()
            del missing[key]
            check(parallel, missing, (count, "hit"), (2, b""))
        check(parallel, dict(env, ALUNAN_THREADS="one"), (count, "hit"), (2, b""))


def observed(alunan, name, work):
    package = Path(__file__).resolve().parent
    code = subprocess.check_output(
        [alunan, "dump-c", "--locked", "--bin", name],
        cwd=package,
        text=True,
    )
    # Identify the public matcher by its source name. Function numbers vary by bin.
    code, hooks = re.subn(
        r"// \w+_matches at line [^\n]+\nstatic _Bool f\d+\(Bytes v0, Bytes v1\) \{",
        r"\g<0>\n    observe_match(v0.data, v0.len);",
        code,
    )
    if hooks != 1:
        raise AssertionError(f"{name}: expected one search::matches, got {hooks}")
    binary = work / name
    observer = package / "verify_parallel.c"
    subprocess.run(
        ["cc", "-std=c11", "-O2", "-UNDEBUG", "-pthread", "-include", observer,
         "-x", "c", "-", "-o", binary],
        input=code,
        text=True,
        check=True,
    )
    return binary


def clean(trace):
    if not trace.endswith(b", clean\n"):
        raise AssertionError(f"missing cleanup: {trace!r}")


def check_workers(recursive, parallel, root):
    root.mkdir()
    (root / "data").write_bytes(b"A hit\nB hit\n")
    env = dict(tree_grants(root), ALUNAN_THREADS="all")
    expected = reference(recursive, root, "hit")
    single = run(parallel, dict(env, MAX_WORKERS="1"), "1", "hit")
    compare(single.stderr, expected, single.returncode, single.stdout)
    clean(single.stderr)
    for order in ("AB", "BA"):
        result = run(parallel, dict(env, FIRST=order[0]), "2", "hit")
        compare(order, expected, result.returncode, result.stdout)
        if result.stderr != order.encode() + b"joined 2, clean\n":
            raise AssertionError(result.stderr)

    for fault in ({"FIRST": "B", "CANCEL": "1"}, {"FAIL_SECOND": "1"}):
        result = run(parallel, {**env, **fault}, "2", "hit")
        compare((fault, result.stderr), (2, b""), result.returncode, result.stdout)
        clean(result.stderr)


def check_read_error(recursive, parallel, root):
    root.mkdir()
    (root / "data").write_bytes(b"hit complete\nhit partial")
    env = dict(tree_grants(root), ALUNAN_THREADS="all", FAIL_READ="1")
    result = run(recursive, env, "hit")
    compare("read error", (2, b"./data:1:hit complete\n"), result.returncode, result.stdout)
    clean(result.stderr)
    for count in ("1", "2"):
        actual = run(parallel, env, count, "hit")
        compare((count, actual.stderr), (2, result.stdout), actual.returncode, actual.stdout)
        clean(actual.stderr)


def check_batches(recursive, parallel, root):
    root.mkdir()
    for size in (65532, 65536, 65537):
        # The first read ends on LF, then four or five bytes short of LF.
        (root / "data").write_bytes(b"hit\n" + b"x" * (size - 4) + b"hit\nhit\n")
        expected = reference(recursive, root, "hit")
        for count in ("1", "2"):
            env = dict(tree_grants(root), ALUNAN_THREADS="all", MAX_WORKERS=count)
            result = run(parallel, env, count, "hit")
            compare((size, count, result.stderr), expected, result.returncode, result.stdout)
            clean(result.stderr)


def check_pipe(recursive, parallel, root):
    root.mkdir()
    (root / "many").write_bytes((b"hit" + b"x" * 1020 + b"\n") * 2048)
    (root / "next").write_bytes(b"hit after\nhit again\n")
    env = dict(tree_grants(root), ALUNAN_THREADS="all", MAX_WORKERS="2")
    expected = reference(recursive, root, "hit")
    command = [parallel, "2", "hit"]
    with paused_writer(command, env) as child:
        output, error = child.communicate(timeout=TIMEOUT)
        compare(error, expected, child.returncode, output)
        clean(error)
    with paused_writer(command, env) as child:
        child.send_signal(signal.SIGINT)
        output, error = child.communicate(timeout=TIMEOUT)
        if not 0 < len(output) < len(expected[1]):
            raise AssertionError(f"SIGINT after {len(output)} bytes: {error!r}")
        compare(error, (2, expected[1][: len(output)]), child.returncode, output)
        clean(error)
    with paused_writer(command, env) as child:
        child.stdout.close()
        status = child.wait(timeout=TIMEOUT)
        error = child.stderr.read()
        if status != 2:
            raise AssertionError(f"closed pipe: exit {status}, {error!r}")
        clean(error)


def main(alunan, recursive, parallel):
    with TemporaryDirectory() as work:
        root = Path(work).resolve()
        check_inputs(recursive, parallel, root / "inputs")
        observed_recursive = observed(alunan, "recursive", root)
        observed_parallel = observed(alunan, "parallel", root)
        check_workers(recursive, observed_parallel, root / "workers")
        check_read_error(observed_recursive, observed_parallel, root / "read")
        check_pipe(recursive, observed_parallel, root / "pipe")
        check_batches(recursive, observed_parallel, root / "batches")
    print("Parallel search checks passed.")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*(Path(path).resolve(strict=True) for path in sys.argv[1:]))
