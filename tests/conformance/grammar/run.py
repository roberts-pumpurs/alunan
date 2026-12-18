import os
import tempfile
from pathlib import Path

from acceptance import acceptance
from precedence import precedence


def main():
    alunan = os.environ.get("ALUNAN", "")
    if not os.path.isabs(alunan):
        raise SystemExit("Set ALUNAN to the absolute path of the compiler")

    here = Path(__file__).resolve().parent
    for cases in (acceptance, precedence):
        with tempfile.TemporaryDirectory(dir=here) as work:
            os.environ.update(HOME=work, TMPDIR=work, XDG_CACHE_HOME=work,
                              CLANG_MODULE_CACHE_PATH=f"{work}/clang", XCRUN_NO_CACHE="1",
                              ZIG_GLOBAL_CACHE_DIR=f"{work}/zig", ZIG_LOCAL_CACHE_DIR=f"{work}/local")
            os.chdir(work)
            try:
                cases(alunan)
            finally:
                os.chdir(here)


if __name__ == "__main__":
    main()
