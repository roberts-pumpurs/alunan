"""Check indexed reads against committed byte maps and replace the log at scan EOF."""

import os
import re
import runpy
import signal
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
STORE = PACKAGE.parent / "store"
store = runpy.run_path(str(STORE / "verify.py"))
encode, decode, run = store["encode"], store["decode"], store["run"]

KEY = b"k\0"
VALUE = bytes(range(256)) * 20


def build(compiler, work):
    store["build"](compiler, work, "commit")
    env = dict(os.environ, TMPDIR=str(work), CLANG_MODULE_CACHE_PATH=str(work / "modules"))
    for package, name, args in [(STORE, "replay", ["--bin", "replay"]), (PACKAGE, "query", [])]:
        subprocess.run([compiler, "build", "--locked", *args, "-o", work / name],
                       cwd=package, env=env, check=True)
    source = work / "query.c"
    with source.open("wb") as out:
        subprocess.run([compiler, "dump-c", "--locked"], cwd=PACKAGE, env=env, stdout=out, check=True)
    subprocess.run(["cc", "-std=c11", "-include", PACKAGE / "faults/io.h", source,
                    "-o", work / "query-faults"], cwd=work, env=env, check=True)


def verify(work):
    root = work / "managed"
    root.mkdir()
    log = root / "store.log"
    read = {"ALUNAN_DIR_READ_Store": f"managed:{root}"}
    append = {"ALUNAN_DIR_APPEND_Store": f"managed:{root}"}
    both = {**read, **append}

    def query(key, status, value=b"", *, grants=read, fault=None, events=None):
        binary = work / ("query-faults" if fault else "query")
        env = dict(grants, STORE_FAULT=fault) if fault else grants
        if fault == "rename":
            env.update(STORE_OFFSET=str(log.read_bytes().index(value)), STORE_LENGTH=str(len(value)))
        result = subprocess.run([binary], cwd=work, env=env, input=key, capture_output=True, check=False, timeout=10)
        case = (key[:16], len(key), fault, result.stderr)
        if result.returncode != status:
            raise AssertionError((case, "expected exit", status, "got", result.returncode))
        if status != 2 and result.stdout != value:
            raise AssertionError((case, "unexpected stdout", result.stdout[:32]))
        if fault and not re.fullmatch(events, result.stderr):
            raise AssertionError((case, "expected I/O", events))

    def reopen(prefix, expected, stop=0, tail=b""):
        accepted = run(work / "replay", read, stop, output=prefix)
        assert decode(accepted) == expected
        for key in sorted(expected.keys() | {b"", b"k", KEY, b"gone", b"\xff", b"missing"}):
            if stop == 4:
                query(key, 4)
            elif key in expected:
                query(key, 0, expected[key])
            else:
                query(key, 1)
        assert log.read_bytes() == prefix + tail

    query(KEY, 2)
    assert not log.exists()
    log.touch()
    reopen(b"", {})
    first = encode([(KEY, b"first"), (b"k", b""), (b"gone", b"live"), (b"", b"\0\xff")])
    before = {KEY: b"first", b"k": b"", b"gone": b"live", b"": b"\0\xff"}
    run(work / "commit", both, 0, first)
    reopen(first, before)
    for grants in [{}, append, {"ALUNAN_DIR_READ_Store": str(root)}]:
        query(KEY, 2, grants=grants)
    query(b"x" * 65535, 1)
    query(b"x" * 65536, 2)

    second = encode([(KEY, None), (KEY, VALUE), (b"gone", None), (b"", b"updated"),
                     (b"\xff", b"\x80\0")])
    # The commit fixture stops just after the delete, before its replacement.
    run(work / "commit", both, -signal.SIGKILL, second, fault="kill-partial", events=b"W+")
    reopen(first, before, 3, second[:14])
    log.write_bytes(first + second[:-1])
    reopen(first, before, 3, second[:-1])
    damaged = second[:-2] + bytes([second[-2] ^ 1]) + second[-1:]
    log.write_bytes(first + damaged)
    reopen(first, before, 4, damaged)
    query(KEY, 4, fault="observe", events=b"OR+ECD")
    query(KEY, 2, fault="file-close", events=b"OR+ECFD")

    log.write_bytes(first)
    run(work / "commit", both, 0, second)
    reopen(first + second, {KEY: VALUE, b"k": b"", b"": b"updated", b"\xff": b"\x80\0"})

    # O opens the log, R scans, E reaches EOF, P reads at an offset,
    # C closes the file and D closes the directory. F marks an injected failure.
    query(b"gone", 1, fault="observe", events=b"OR+ECD")
    query(b"gone", 2, fault="file-close", events=b"OR+ECFD")
    query(b"k", 0, fault="observe", events=b"OR+ECD")
    query(KEY, 0, VALUE, fault="short", events=b"OR{2,}EP{2,}CD")
    for fault, events in [
        ("input", b"(F|OFC)D"),
        ("scan", b"ORFCD"),
        ("value", b"OR+EPFCD"),
        ("value-eof", b"OR+EPFCD"),
        ("file-close", b"OR+EP+CFD"),
        ("dir-close", b"OR+EP+CDF"),
        ("output", b"OR+EP+(CF|FC)D"),
    ]:
        query(KEY, 2, fault=fault, events=events)

    # The old offset now falls inside a different value. The new offset exceeds 65535.
    padding = b"." * 65527
    replacement = encode([(b"pad", padding)]) + encode([(KEY, b"new")])
    (root / "next.log").write_bytes(replacement)
    query(KEY, 0, VALUE, fault="rename", events=b"OR+ENP+CD")
    reopen(replacement, {b"pad": padding, KEY: b"new"})


if __name__ == "__main__":
    with TemporaryDirectory(dir=PACKAGE) as directory:
        work = Path(directory)
        build(Path(sys.argv[1]).resolve(), work)
        verify(work)
    print("Native store queries matched replay before and after log replacement")
