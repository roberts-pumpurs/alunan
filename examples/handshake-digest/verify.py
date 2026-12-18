"""Run the locked WebSocket digest caller outside the repository."""

import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent


def main(compiler):
    with TemporaryDirectory() as work:
        library = Path(work) / "handshake-digest"
        caller = library / "tests/caller"
        for source, target in ((PACKAGE, library), (PACKAGE / "tests/caller", caller)):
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
        if any(line.startswith(("request ", "binding ", "provider ")) for line in report.splitlines()):
            raise AssertionError(report)
        subprocess.run([compiler, "run", "--locked"], cwd=caller, check=True)
        native = Path(work) / "native"
        subprocess.run([compiler, "build", "--locked", "-o", native], cwd=caller, check=True)
        subprocess.run([native], cwd=caller, env={}, check=True)

        def rejected(diagnostic):
            result = subprocess.run(check, cwd=caller, capture_output=True, text=True)
            if result.returncode != 2 or diagnostic not in result.stderr:
                raise AssertionError((diagnostic, result))

        source = caller / "src/main.alu"
        original = source.read_text()
        source.write_text(original.replace("use handshake_digest::sha1;", ""))
        rejected("unknown function `sha1`")
        for size in (19, 21):
            source.write_text(original.replace("[0u8; 20]", f"[0u8; {size}]"))
            rejected("dest.len() == 20")
        source.write_text(original)

        lock = caller / "alunan.lock"
        locked = lock.read_text()
        lock.unlink()
        rejected("alunan.lock is missing or stale under --locked")
        lock.write_text(locked)

        manifest = library / "alunan.toml"
        manifest.write_text(manifest.read_text().replace("0.1.0", "0.1.1"))
        rejected("alunan.lock is missing or stale under --locked")
        manifest.unlink()
        rejected("dependencies.handshake_digest")

    print("The locked caller passed in both engines and checked on wasm32-wasip2 and wasm32-wasip3.")
    print("Locked checks rejected wrong buffer sizes, missing imports or packages and missing or stale locks.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
