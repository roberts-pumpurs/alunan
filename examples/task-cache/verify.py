"""Exercise the native cache reader and publisher with independent grants."""

import hashlib
import subprocess
import sys
import time
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/caller"
KEY = bytes(range(32))
OUTPUTS = bytes(range(32, 64))
OBSERVED = KEY + OUTPUTS
INVALID = b"ATC\x01\x00"


def identity(name):
    return hashlib.sha256(name.encode()).digest()


def success(name, observed=OBSERVED):
    return b"ATC\x01\x01" + identity(name) + observed


def build(compiler, work, target, fixture):
    binary = work / target
    subprocess.run(
        [compiler, "build", "--locked", "--bin", target, "-o", binary], cwd=CALLER, check=True
    )
    source = binary.with_suffix(".c")
    with source.open("wb") as out:
        subprocess.run(
            [compiler, "dump-c", "--locked", "--bin", target], cwd=CALLER, stdout=out, check=True
        )
    injected = work / f"{target}-faults"
    subprocess.run(["cc", "-std=c11", "-include", fixture, source, "-o", injected], check=True)
    return binary, injected


def run(binary, grants, args, data, expected):
    result = subprocess.run(
        [binary, *args], env=grants, input=data, capture_output=True, timeout=5, check=False
    )
    if result.returncode != expected:
        raise AssertionError((expected, result))
    return result.stderr


def interrupt(writer, write, path):
    with subprocess.Popen([writer, "miss", "test"], env=write, stdin=subprocess.PIPE) as process:
        try:
            deadline = time.monotonic() + 5
            while path.read_bytes() != INVALID:
                if process.poll() is not None or time.monotonic() >= deadline:
                    raise AssertionError(
                        "The writer did not invalidate before waiting for the result"
                    )
                time.sleep(0.01)
            assert process.poll() is None
        finally:
            process.kill()


def verify(compiler, work):
    reader, short_reader = build(compiler, work, "cache_lookup", CALLER / "read-errors.c")
    writer, faulty_writer = build(
        compiler, work, "store", PACKAGE.parents[1] / "tests/library/publication-errors.c"
    )
    root = work / "cache"
    root.mkdir()
    read = {"ALUNAN_DIR_READ_Cache": f"managed:{root}"}
    write = {f"ALUNAN_DIR_{op}": f"managed:{root}" for op in ("CREATE", "RENAME", "SYNC")}

    def lookup(status, name="test", observed=OBSERVED):
        run(reader, read, [name], observed, status)

    def store(outcome=b"S" + OBSERVED, status=0, name="test"):
        run(writer, write, ["miss", name], outcome, status)

    path = root / identity("test").hex()
    record = success("test")
    lookup(1)
    store()
    assert path.read_bytes() == record
    lookup(0)
    lookup(1, observed=bytes(32) + OUTPUTS)
    lookup(1, observed=KEY + bytes(32))
    assert path.read_bytes() == record

    changed = bytes(reversed(OBSERVED))
    store(b"S" + changed)
    lookup(0, observed=changed)
    lookup(1)
    store()
    lookup(1, observed=changed)
    lookup(0)

    interrupt(writer, write, path)
    lookup(1)
    store()
    lookup(0)

    for outcome, status in [(b"", 64), (b"F", 20), (b"C", 21), (b"S" + OBSERVED[:-1], 64)]:
        lookup(1, observed=bytes(64))
        store(outcome, status)
        assert path.read_bytes() == INVALID
        lookup(1)
        store()
        lookup(0)

    for bad in [
        b"",
        record[:5],
        record[:-1],
        record + b"\0",
        record + bytes(4096),
        b"X" + record[1:],
        b"ATC\x02" + record[4:],
        INVALID + record[5:],
        success("other"),
    ]:
        path.write_bytes(bad)
        lookup(1)
        assert path.read_bytes() == bad

    for name in ["test", "Test", "test_", "test-", "a" * 512, "a" * 512 + "b"]:
        store(name=name)
        assert (root / identity(name).hex()).read_bytes() == success(name)
        lookup(0, name)
    lookup(0)
    before = {p.name: p.read_bytes() for p in root.iterdir()}
    for name in ["", ".", "..", "../outside", "/absolute", "a/b", "a.b", "a b", "a\n", "é"]:
        lookup(3, name)
        store(status=3, name=name)
        run(writer, write, ["success", name], OBSERVED, 3)
    assert {p.name: p.read_bytes() for p in root.iterdir()} == before

    run(reader, {}, ["test"], OBSERVED, 2)
    for grant in write:
        run(writer, {k: v for k, v in write.items() if k != grant}, ["miss", "test"], b"F", 2)
        run(writer, {**write, grant: f"managed:{work}"}, ["miss", "test"], b"F", 2)
    assert path.read_bytes() == record

    outside = work / "outside"
    outside.write_bytes(record)
    path.unlink()
    path.symlink_to(outside)
    lookup(4)
    store(b"F", 20)
    assert not path.is_symlink() and path.read_bytes() == INVALID
    assert outside.read_bytes() == record
    path.unlink()
    path.hardlink_to(outside)
    run(writer, write, ["success", "test"], bytes(64), 0)
    assert path.read_bytes() == success("test", bytes(64))
    assert outside.read_bytes() == record

    store()
    for fault, status in [
        ({}, 0),
        ({"FAIL_EOF": "1"}, 5),
        ({"FAIL_CLOSE": "1"}, 6),
        ({"FAIL_EOF": "1", "FAIL_CLOSE": "1"}, 7),
    ]:
        run(short_reader, {**read, **fault}, ["test"], OBSERVED, status)
    path.write_bytes(record + bytes(4096))
    run(short_reader, read, ["test"], OBSERVED, 1)

    for operation, data, replacement in [
        ("miss", b"S" + bytes(64), INVALID),
        ("success", bytes(64), success("test", bytes(64))),
    ]:
        for fault, status, visible in [
            ("write", 6, record),
            ("refuse", 9, record),
            ("dirsync", 11, replacement),
            ("dirclose", 12, replacement),
            ("ambiguous", 10, replacement),
        ]:
            path.write_bytes(record)
            grants = {**write, "FAIL_PUBLISH": fault}
            trace = run(faulty_writer, grants, [operation, "test"], data, status)
            assert trace.count(b"R") == 1  # One directory release per replacement attempt.
            assert path.read_bytes() == visible
        reused = root / ".alunan-tmp-0"
        assert reused.read_bytes() == b"other"
        reused.unlink()


if __name__ == "__main__":
    with TemporaryDirectory(dir=PACKAGE) as work:
        verify(Path(sys.argv[1]).resolve(), Path(work))
    print("Native lookup and publication passed with separate grants and injected I/O failures.")
