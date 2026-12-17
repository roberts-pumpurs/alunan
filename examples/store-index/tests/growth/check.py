"""Refuse each growth in the native caller and check every release."""

import os
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

GROWTH = Path(__file__).resolve().parent


def main(compiler):
    subprocess.run([compiler, "run", "--locked"], cwd=GROWTH, check=True)
    source = subprocess.check_output([compiler, "dump-c", "--locked"], cwd=GROWTH)
    host = (GROWTH.parents[3] / "tests/native_host.c").read_bytes()
    with TemporaryDirectory(dir=GROWTH) as work:
        binary = Path(work) / "growth"
        subprocess.run(
            ["cc", "-std=c11", "-UNDEBUG", "-x", "c", "-", "-o", binary],
            input=b"#define main run_program\n" + source + b"\n" + host, check=True,
        )
        for fail in range(5):
            requests = fail or 4
            releases = fail - 1 if fail else 4
            env = dict(os.environ, ALUNAN_TEST_RELEASE_ORDER="1234"[:releases])
            result = subprocess.run(
                [binary, "0", str(fail), "0", "0", str(requests), "0"],
                env=env, check=False,
            )
            if result.returncode != (3 if fail else 0):
                raise AssertionError((fail, result.returncode))
    print("Both engines refused the fifth insert. Native checked all releases on success and four refusals.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
