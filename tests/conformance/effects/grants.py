import json
import os
import runpy
import shutil
import subprocess
from pathlib import Path

from declarations import label


def invoke(*command, cwd=None, env=None, stdin=subprocess.DEVNULL, status=0):
    result = subprocess.run(command, cwd=cwd, env=env, stdin=stdin, capture_output=True, timeout=120, check=False)
    if result.returncode != status or result.stderr:
        raise AssertionError((env, status, result))
    return result.stdout


def missing_append(alunan):
    main = Path("store/src/bin/commit.alu").resolve()
    library = Path("store/src/lib.alu").resolve()
    source = main.read_bytes()
    main.write_bytes(source.replace(b" FsAppend<Store>,", b""))

    call = "commit(readDir, appendDir, Store.pattern, &frame[0..n], alloc)"
    error = label(main, call, "commit requires FsAppend<Store>")
    error["related"] = [
        label(main, "fn main", "main does not declare FsAppend<Store>", through="Stall"),
        label(library, "fn commit", "commit declares its effects here", through="Stall"),
    ]
    report = json.loads(invoke(alunan, "check", "--json", "--locked", "--bin", "commit",
                               cwd="store", status=1))
    if report != {"version": 1, "diagnostics": [error]}:
        raise AssertionError((error, report))
    main.write_bytes(source)


def create_log(directory, frame):
    directory.mkdir()
    log = directory / "store.log"
    with log.open("xb") as file:
        file.write(frame)
        file.flush()
        os.fsync(file.fileno())
    fd = os.open(directory, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)
    return log


def grants(alunan):
    examples = Path(__file__).resolve().parents[3] / "examples"
    for package in ("store", "store-log", "file-reader"):
        shutil.copytree(examples / package / "src", Path(package) / "src")
        for name in ("alunan.toml", "alunan.lock"):
            shutil.copyfile(examples / package / name, Path(package) / name)

    missing_append(alunan)
    work = Path.cwd()
    for name in ("commit", "replay"):
        invoke(alunan, "build", "--locked", "--bin", name, "-o", work / name, cwd="store")

    encode = runpy.run_path(str(examples / "store/verify.py"))["encode"]
    first = encode([(b"k", b"first")])
    second = encode([(b"k", b"\x00\xff")])
    other = first + encode([(b"k", b"\xff\x00")])
    live = create_log(work / "live", first)
    archive = create_log(work / "archive", other)
    read = {"ALUNAN_DIR_READ_Store": f"managed:{live.parent}"}
    append = {"ALUNAN_DIR_APPEND_Store": f"managed:{live.parent}"}
    readers = dict(read, ALUNAN_DIR_READ_Archive=f"managed:{archive.parent}")

    frame = work / "frame"
    frame.write_bytes(second)

    def run(name, env, expected_log, *, status=0, output=b"", consumed=0):
        with frame.open("rb") as stdin:
            stdout = invoke(work / name, env=env, stdin=stdin, status=status)
            actual = stdout, stdin.tell(), live.read_bytes(), archive.read_bytes()
        expected = output, consumed, expected_log, other
        if actual != expected:
            raise AssertionError((name, env, expected, actual))

    for denied in ({}, read, append, dict(read, ALUNAN_DIR_APPEND_Store=str(live.parent))):
        run("commit", denied, first, status=2)
    empty = work / "empty"
    empty.mkdir()
    run("commit", dict(read, ALUNAN_DIR_APPEND_Store=f"managed:{empty}"), first,
        status=2, consumed=len(second))
    if (empty / "store.log").exists():
        raise AssertionError("append created a missing log")

    history = first + second
    run("commit", {**read, **append}, history, consumed=len(second))
    run("replay", append, history, status=2)
    linked = work / "linked"
    linked.mkdir()
    (linked / "store.log").symlink_to(archive)
    run("replay", {"ALUNAN_DIR_READ_Store": f"managed:{linked}"}, history, status=2)
    run("replay", readers, history, output=history)

    policy = Path("store/src/bin/policy/mod.alu")
    policy.write_text(policy.read_text() +
                      '\npub struct Archive implements PathPolicy { const pattern: Bytes = b"store.log" }\n')
    replay = Path("store/src/bin/replay.alu")
    replay.write_text(replay.read_text().replace("policy::Store;", "policy::Archive as Store;"))
    invoke(alunan, "build", "--locked", "--bin", "replay", "-o", work / "mutant", cwd="store")
    run("mutant", read, history, status=2)
    run("mutant", readers, history, output=other)
    print("Native store grants passed. Replay and its Archive mutation exited 0 with different bytes.")
