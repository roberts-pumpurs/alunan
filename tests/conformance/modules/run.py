"""Run with ALUNAN set to the absolute path of the compiler."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
ALUNAN = os.environ.get("ALUNAN", "")


def invoke(*command, expected=b""):
    result = subprocess.run(command, input=b"", capture_output=True, timeout=120)
    if result.returncode or result.stderr or result.stdout != expected:
        raise AssertionError((expected, result))
    if Path("alunan.lock").read_bytes() != (HERE / "client/alunan.lock").read_bytes():
        raise AssertionError((command, "alunan.lock changed"))


def execute(name, expected):
    invoke(ALUNAN, "check", "--locked")
    # Modular Stdout selects native execution. Compare the bytes without it in the interpreter.
    invoke(ALUNAN, "run", "--locked", "--bin", "compare", "--", expected)
    line = expected + b"\n"
    invoke(ALUNAN, "run", "--locked", "--bin", "client", expected=line)
    invoke(ALUNAN, "build", "--locked", "--bin", "client", "-o", name)
    invoke(f"./{name}", expected=line)
    print(f"{name} interpreter matched {expected!r}, run and built client printed {line!r}")


def main():
    if not os.path.isabs(ALUNAN):
        raise SystemExit("Set ALUNAN to the absolute path of the compiler")
    with tempfile.TemporaryDirectory(dir=HERE) as work:
        os.environ.update(HOME=work, TMPDIR=work, XDG_CACHE_HOME=work,
                          CLANG_MODULE_CACHE_PATH=f"{work}/clang", XCRUN_NO_CACHE="1",
                          ZIG_GLOBAL_CACHE_DIR=f"{work}/zig", ZIG_LOCAL_CACHE_DIR=f"{work}/local")
        client = (HERE / "client").relative_to(ROOT)
        for package in (client, client / "roles", "examples/issue-auth", "examples/base64"):
            dest = Path(work) / package
            shutil.copytree(ROOT / package / "src", dest / "src")
            shutil.copyfile(ROOT / package / "alunan.toml", dest / "alunan.toml")
        os.chdir(Path(work) / client)
        shutil.copyfile(HERE / "client/alunan.lock", "alunan.lock")
        execute("original", b"cmVhZA==")
        codec = Path(work) / "examples/base64/src/lib.alu"
        codec.write_text(codec.read_text().replace("b'='", "b'!'"))
        execute("mutant", b"cmVhZA!!")
        os.chdir(HERE)


if __name__ == "__main__":
    main()
