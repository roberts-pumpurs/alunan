"""Run with ALUNAN set to the absolute path of the compiler."""

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

from rejection import rejections

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
CLIENT = (HERE / "client").relative_to(ROOT)
ALUNAN = os.environ.get("ALUNAN", "")


def execute(client, name, expected, wrong):
    lock = (HERE / "client/alunan.lock").read_bytes()

    def invoke(*command, stdout=b"", status=0):
        env = {**os.environ, "PATH": ""} if command[1:2] == ("run",) else None
        result = subprocess.run(command, cwd=client, input=b"", capture_output=True,
                                timeout=120, env=env, check=False)
        if result.returncode != status or result.stderr or result.stdout != stdout:
            raise AssertionError((status, stdout, result))
        if (client / "alunan.lock").read_bytes() != lock:
            raise AssertionError((command, "alunan.lock changed"))

    invoke(ALUNAN, "check", "--locked")
    compare = (ALUNAN, "run", "--locked", "--bin", "compare", "--")
    invoke(*compare, expected)
    invoke(*compare, wrong, status=1)
    invoke(ALUNAN, "build", "--locked", "--bin", "client", "-o", name)
    invoke(f"./{name}", stdout=expected + b"\n")
    print(f"{name} interpreter matched {expected!r}, native printed {expected!r} with a newline")


def main():
    if not os.path.isabs(ALUNAN):
        raise SystemExit("Set ALUNAN to the absolute path of the compiler")
    with tempfile.TemporaryDirectory(dir=HERE) as work:
        os.environ.update(HOME=work, TMPDIR=work, XDG_CACHE_HOME=work,
                          CLANG_MODULE_CACHE_PATH=f"{work}/clang", XCRUN_NO_CACHE="1",
                          ZIG_GLOBAL_CACHE_DIR=f"{work}/zig", ZIG_LOCAL_CACHE_DIR=f"{work}/local")
        for package in (CLIENT, CLIENT / "roles", "examples/issue-auth", "examples/base64"):
            dest = Path(work) / package
            shutil.copytree(ROOT / package / "src", dest / "src")
            shutil.copyfile(ROOT / package / "alunan.toml", dest / "alunan.toml")
        client = Path(work) / CLIENT
        shutil.copyfile(HERE / "client/alunan.lock", client / "alunan.lock")
        original, mutant = b"cmVhZA==", b"cmVhZA!!"
        execute(client, "original", original, mutant)
        examples = Path(work) / "examples"
        codec = examples / "base64/src/lib.alu"
        source = codec.read_bytes()
        codec.write_bytes(source.replace(b"b'='", b"b'!'"))
        execute(client, "mutant", mutant, original)
        codec.write_bytes(source)

        caller = "issue-auth/tests/caller"
        shutil.copytree(ROOT / "examples" / caller, examples / caller)
        rejections(ALUNAN, examples)


if __name__ == "__main__":
    main()
