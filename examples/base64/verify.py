"""Verify the locked Base64 caller with only the two packages present."""

import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent


def main(compiler):
    with TemporaryDirectory() as work:
        library = Path(work) / "base64"
        caller = library / "tests/caller"
        for source, target in ((PACKAGE, library), (PACKAGE / "tests/caller", caller)):
            shutil.copytree(source / "src", target / "src")
            for name in ("alunan.toml", "alunan.lock"):
                shutil.copyfile(source / name, target / name)

        check = [compiler, "check", "--locked"]
        subprocess.run(check, cwd=library, check=True)
        subprocess.run(check, cwd=caller, check=True)
        subprocess.run([*check, "--target", "wasm32-wasip2"], cwd=caller, check=True)
        subprocess.run([compiler, "run", "--locked"], cwd=caller, check=True)
        native = Path(work) / "native"
        subprocess.run([compiler, "build", "--locked", "-o", native], cwd=caller, check=True)
        subprocess.run([native], cwd=caller, check=True)

        (library / "src/lib.alu").unlink()
        result = subprocess.run(check, cwd=caller, capture_output=True, text=True)
        if result.returncode != 2 or "no crate roots for base64" not in result.stderr:
            raise AssertionError(("expected missing Base64 library", result.returncode, result.stderr))

    print("Base64 caller passed in both engines and checked on wasm32-wasip2.")
    print("The locked check failed as expected without the Base64 library.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
