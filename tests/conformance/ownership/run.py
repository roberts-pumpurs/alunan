"""Run with ALUNAN set to the absolute path of the compiler."""

import os
import subprocess
import tempfile
from pathlib import Path

from cleanup import cleanup
from moves import moves


def invoke(*command, status=0):
    env = {**os.environ, "PATH": ""} if command[1:2] == ("run",) else None
    result = subprocess.run(command, input=b"", capture_output=True, timeout=120, check=False, env=env)
    if result.returncode != status or result.stderr:
        raise AssertionError(result)
    return result.stdout


def main():
    alunan = os.environ.get("ALUNAN", "")
    if not os.path.isabs(alunan):
        raise SystemExit("Set ALUNAN to the absolute path of the compiler")
    here = Path(__file__).resolve().parent
    for cases in (moves, cleanup):
        with tempfile.TemporaryDirectory(dir=here) as work:
            os.chdir(work)
            os.environ.update(HOME=work, TMPDIR=work, XDG_CACHE_HOME=work,
                              CLANG_MODULE_CACHE_PATH=f"{work}/clang", XCRUN_NO_CACHE="1",
                              ZIG_GLOBAL_CACHE_DIR=f"{work}/zig", ZIG_LOCAL_CACHE_DIR=f"{work}/local")
            cases(alunan, invoke)
            os.chdir(here)


if __name__ == "__main__":
    main()
