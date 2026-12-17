"""Run python3 -B examples/search/measure_parallel.py RECURSIVE PARALLEL."""

import os
import subprocess
import sys
import time
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory

from verify import SNAPSHOT, compare, extract_snapshot, tree_grants


def large_tree(root):
    root.mkdir()
    miss = b"x" * 255 + b"\n"
    hit = b"x" * 244 + b"openChecked\n"
    block = miss * 255 + hit
    for i in range(64):
        (root / str(i)).write_bytes(block * 16)


def sample(command, env, expected, work):
    with (work / "output").open("w+b") as output, (work / "error").open("w+b") as error:
        redirect = [(os.POSIX_SPAWN_DUP2, output.fileno(), 1),
                    (os.POSIX_SPAWN_DUP2, error.fileno(), 2)]
        start = time.monotonic_ns()
        pid = os.posix_spawn(command[0], command, env, file_actions=redirect)
        _, status, usage = os.wait4(pid, 0)
        elapsed = (time.monotonic_ns() - start) / 1e6
        error.seek(0)
        diagnostics = error.read()
        if diagnostics:
            raise AssertionError(diagnostics)
        output.seek(0)
        compare(command, (0, expected), os.waitstatus_to_exitcode(status), output.read())
    rss = usage.ru_maxrss / (1024 if sys.platform == "darwin" else 1)
    return elapsed, rss


def measure(root, recursive, parallel):
    expected = subprocess.check_output([
        "rg", "--no-config", "--hidden", "--no-ignore", "--sort", "path",
        "--color", "never", "--no-heading", "-nHF", "--", "openChecked", ".",
    ], cwd=root)
    print(root.name, len(expected.splitlines()), "matches,", len(expected), "bytes")
    grants = tree_grants(root)
    threads = dict(grants, ALUNAN_THREADS="all")
    cases = [
        ([recursive, "openChecked"], grants),
        ([parallel, "1", "openChecked"], threads),
        ([parallel, "2", "openChecked"], threads),
    ]
    runs = [[], [], []]
    for trial in range(6):
        for i in (range(3) if trial % 2 == 0 else reversed(range(3))):
            command, env = cases[i]
            result = sample(command, env, expected, root.parent)
            if trial:
                runs[i].append(result)
    for (command, _), results in zip(cases, runs):
        print(Path(command[0]).name, *command[1:])
        for unit, values in zip(("ms", "KiB peak RSS"), zip(*results)):
            print(f"  {median(values):.1f} {unit}, range {min(values):.1f} to {max(values):.1f}")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    binaries = [str(Path(arg).resolve(strict=True)) for arg in sys.argv[1:]]
    with TemporaryDirectory() as work:
        base = Path(work).resolve()
        extract_snapshot(base / SNAPSHOT)
        large_tree(base / "64MiB")
        measure(base / SNAPSHOT, *binaries)
        measure(base / "64MiB", *binaries)
