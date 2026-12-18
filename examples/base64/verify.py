"""Verify the locked Base64 caller with only the three packages present."""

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
        for source, target in (
            (PACKAGE, library),
            (PACKAGE / "tests/caller", caller),
            (PACKAGE.parent / "handshake-digest", Path(work) / "handshake-digest"),
        ):
            shutil.copytree(source / "src", target / "src")
            for name in ("alunan.toml", "alunan.lock"):
                shutil.copyfile(source / name, target / name)

        check = [compiler, "check", "--locked"]
        subprocess.run(check, cwd=library, check=True)
        subprocess.run(check, cwd=caller, check=True)
        for target in ("wasm32-wasip2", "wasm32-wasip3"):
            subprocess.run([*check, "--target", target], cwd=caller, check=True)
        report = subprocess.check_output(
            [compiler, "explain", "--host", "--locked"], cwd=caller, text=True
        )
        if any(line.startswith(("request ", "provider ")) for line in report.splitlines()):
            raise AssertionError(report)
        subprocess.run([compiler, "run", "--locked"], cwd=caller, check=True)
        native = Path(work) / "native"
        subprocess.run([compiler, "build", "--locked", "-o", native], cwd=caller, check=True)
        subprocess.run([native], cwd=caller, env={}, check=True)

        (library / "alunan.toml").unlink()
        result = subprocess.run(check, cwd=caller, capture_output=True, text=True, check=False)
        if result.returncode != 2 or "dependencies.base64" not in result.stderr:
            raise AssertionError(("expected missing Base64 package", result.returncode, result.stderr))

    print("Base64 caller passed in both engines and checked on wasm32-wasip2 and wasm32-wasip3.")
    print("The locked check failed as expected without the Base64 package.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
