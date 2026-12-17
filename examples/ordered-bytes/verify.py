"""Run the locked ordered_bytes caller with only the two packages present."""

import os
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent


def native(compiler, caller, binary):
    source = subprocess.check_output([compiler, "dump-c", "--locked"], cwd=caller)
    host = (PACKAGE.parents[1] / "tests/native_host.c").read_bytes()
    subprocess.run(
        ["cc", "-std=c11", "-UNDEBUG", "-x", "c", "-", "-o", binary],
        input=b"#define main run_program\n" + source + b"\n" + host, cwd=caller, check=True,
    )
    for fail, releases, status in [(0, "123", 0), (1, "", 11), (2, "1", 12), (3, "12", 13)]:
        result = subprocess.run(
            [binary, "0", str(fail), "0", "0", str(fail or 3), "0"],
            env=dict(os.environ, ALUNAN_TEST_RELEASE_ORDER=releases), cwd=caller,
        )
        if result.returncode != status:
            raise AssertionError((fail, result.returncode, status))


def rejected(check, caller, diagnostic):
    result = subprocess.run(check, cwd=caller, capture_output=True, text=True)
    if result.returncode != 2 or diagnostic not in result.stderr:
        raise AssertionError((diagnostic, result.returncode, result.stderr))


def main(compiler):
    with TemporaryDirectory() as work:
        library = Path(work) / "ordered-bytes"
        caller = library / "tests/caller"
        for source, target in ((PACKAGE, library), (PACKAGE / "tests/caller", caller)):
            shutil.copytree(source / "src", target / "src")
            for name in ("alunan.toml", "alunan.lock"):
                shutil.copyfile(source / name, target / name)

        check = [compiler, "check", "--locked"]
        subprocess.run(check, cwd=library, check=True)
        subprocess.run(check, cwd=caller, check=True)
        subprocess.run([compiler, "run", "--locked"], cwd=caller, check=True)
        binary = Path(work) / "native"
        subprocess.run([compiler, "build", "--locked", "-o", binary], cwd=caller, check=True)
        subprocess.run([binary], cwd=caller, check=True)
        native(compiler, caller, Path(work) / "count-releases")

        source = caller / "src/main.alu"
        original = source.read_text()
        source.write_text(original.replace("), alloc) else", ")) else", 1))
        rejected(check, caller, "put expects 5 arguments, got 4")
        source.write_text(original.replace("needs Alloc<A>, Free<A>", "needs Free<A>", 1))
        rejected(check, caller, "put requires Alloc<A>")
        source.write_text(original)

        lock = caller / "alunan.lock"
        lock.unlink()
        rejected(check, caller, "alunan.lock is missing or stale under --locked")
        shutil.copyfile(PACKAGE / "tests/caller/alunan.lock", lock)

        (library / "alunan.toml").unlink()
        rejected(check, caller, "dependencies.ordered_bytes")

    print("Both engines preserved earlier entries after refused growth.")
    print("Native releases matched on success and all three allocation failures.")
    print("Locked checks rejected a missing allocator, effect, lock and dependency separately.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
