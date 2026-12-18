"""Run with ALUNAN set to the absolute path of the compiler."""

import os
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))

from conformance.run import ALUNAN
from check import diagnostics
from engines import behavior


def main():
    if not os.path.isabs(ALUNAN):
        raise SystemExit("Set ALUNAN to the absolute path of the compiler")
    with tempfile.TemporaryDirectory(dir=HERE) as work:
        os.environ.update(HOME=work, TMPDIR=work, XDG_CACHE_HOME=work,
                          CLANG_MODULE_CACHE_PATH=f"{work}/clang", XCRUN_NO_CACHE="1",
                          ZIG_GLOBAL_CACHE_DIR=f"{work}/zig", ZIG_LOCAL_CACHE_DIR=f"{work}/local")
        os.chdir(work)
        try:
            diagnostics()
            behavior()
        finally:
            os.chdir(HERE)


if __name__ == "__main__":
    main()
