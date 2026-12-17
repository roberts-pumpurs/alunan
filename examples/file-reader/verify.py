"""Check the locked file_reader caller and trace file and buffer releases."""

import os
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent


def verify_package(compiler, work):
    library = work / "file-reader"
    caller = library / "tests/caller"
    for source, target in ((PACKAGE, library), (PACKAGE / "tests/caller", caller)):
        shutil.copytree(source / "src", target / "src")
        for name in ("alunan.toml", "alunan.lock"):
            shutil.copyfile(source / name, target / name)

    shutil.copyfile(PACKAGE / "tests/caller/faults.c", work / "faults.c")
    env = dict(
        os.environ, HOME=str(work), TMPDIR=str(work), CLANG_MODULE_CACHE_PATH=str(work / "modules")
    )
    check = [compiler, "check", "--locked"]
    subprocess.run(check, cwd=library, env=env, check=True)
    subprocess.run(check, cwd=caller, env=env, check=True)
    subprocess.run(
        [compiler, "build", "--locked", "-o", work / "native"], cwd=caller, env=env, check=True
    )
    with (work / "caller.c").open("wb") as out:
        subprocess.run([compiler, "dump-c", "--locked"], cwd=caller, env=env, stdout=out, check=True)
    subprocess.run(
        ["cc", "-std=c11", "-include", "faults.c", "caller.c", "-o", "probe"],
        cwd=work, env=env, check=True,
    )
    verify_reads(compiler, caller, work)

    def reject(reason):
        result = subprocess.run(check, cwd=caller, env=env, capture_output=True, text=True)
        if result.returncode != 2 or reason not in result.stderr:
            raise AssertionError((reason, result))

    main = caller / "src/main.alu"
    source = main.read_text()
    for effect in ("Alloc<A>", "Free<A>", "FsOpenRead<Input>", "FsRead<Input>", "FsClose<Input>"):
        main.write_text(source.replace(f"{effect}, ", ""))
        reject(f"readFile requires {effect}")
    main.write_text(source)

    lock = caller / "alunan.lock"
    saved = lock.read_bytes()
    lock.unlink()
    reject("alunan.lock is missing or stale under --locked")
    lock.write_bytes(saved)
    (library / "alunan.toml").unlink()
    reject("dependencies.file_reader")


def verify_reads(compiler, caller, work):
    root = work / "input"
    root.mkdir()
    (root / "empty.bin").touch()
    (root / "input.bin").write_bytes(b"a" * 4096 + b"b" * 4096 + b"\xff")
    (root / "denied.txt").touch()
    private = {"HOME": str(work), "TMPDIR": str(work)}
    grant = {**private, "ALUNAN_DIR_READ_Input": f"managed:{root}"}

    def run(command, name, env, status, events=()):
        result = subprocess.run(
            [*command, name], cwd=caller, env=env, capture_output=True, text=True, timeout=5
        )
        if result.returncode != status or result.stdout or result.stderr.splitlines() != list(events):
            raise AssertionError((env, status, events, result))

    for engine in ([compiler, "run", "--locked", "--"], [work / "native"]):
        run(engine, "input.bin", private, 2)
        run(engine, "input.bin", grant, 0)
        run(engine, "empty.bin", grant, 0)
        run(engine, "missing.bin", grant, 10)
        run(engine, "denied.txt", grant, 11)

    probe = [work / "probe"]
    directory = ["directory-closed"]
    run(probe, "input.bin", {}, 2)
    run(probe, "denied.txt", grant, 11, directory)
    run(probe, "missing.bin", grant, 10, directory)
    run(probe, "empty.bin", grant, 0, ["read 0", "close live=0", *directory])

    complete = ["read 1024", "read 0", "close live=1", "released"]
    read_error = ["read 1024", "read-error", "released", "close live=0"]
    growth_error = ["read 1024", "out-of-memory", "released", "close live=0"]
    for close, success, read, growth in [({}, 0, 20, 21), ({"FAIL_CLOSE": "1"}, 30, 40, 41)]:
        env = {**grant, **close}
        run(probe, "input.bin", env, success, complete + directory)
        run(probe, "input.bin", dict(env, FAIL_READ="1"), read, read_error + directory)
        run(probe, "input.bin", dict(env, FAIL_GROWTH="1"), growth, growth_error + directory)


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        verify_package(Path(sys.argv[1]).resolve(), Path(directory))
    print("Locked checks rejected the missing lock, package and each omitted effect.")
    print("Both engines checked grants and bytes. Native traces verified success, Work, Cleanup and Both.")
