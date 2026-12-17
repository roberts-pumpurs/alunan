"""Run python3 -B examples/search/verify_recursive.py PATH_TO_RECURSIVE."""

import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from verify import SNAPSHOT, TIMEOUT, compare, extract_snapshot


def grants(root):
    return {
        f"ALUNAN_DIR_{action}": f"managed:{root}"
        for action in ("LIST", "INSPECT", "DESCEND", "READ_SearchRoot")
    }


def check_snapshot(binary, tree):
    extract_snapshot(tree)
    for pattern, status in [("openChecked", 0), ("absent-pattern-2969554-zz", 1)]:
        expected = subprocess.run(
            [
                "rg", "--no-config", "--hidden", "--no-ignore", "--sort", "path",
                "--color", "never", "--no-heading", "-nHF", "--", pattern, ".",
            ],
            cwd=tree,
            capture_output=True,
            timeout=TIMEOUT,
        )
        if expected.returncode != status or expected.stderr:
            raise AssertionError(f"unexpected ripgrep result: {expected!r}")
        result = subprocess.run(
            [binary, pattern],
            env=grants(tree),
            capture_output=True,
            timeout=TIMEOUT,
        )
        if result.stderr:
            raise AssertionError(f"{pattern}: unexpected stderr {result.stderr!r}")
        compare(pattern, (status, expected.stdout), result.returncode, result.stdout)
        print(f"{SNAPSHOT} {pattern}: {len(result.stdout)} bytes, exit {status}")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    with TemporaryDirectory() as work:
        check_snapshot(Path(sys.argv[1]).resolve(strict=True), Path(work).resolve() / "tree")
