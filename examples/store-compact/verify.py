"""Check native compaction and the next commit against the Python store codec."""

import os
import runpy
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
STORE = PACKAGE.parent / "store"
PUBLICATION = PACKAGE.parent / "store-publication"
publication = runpy.run_path(str(PUBLICATION / "verify.py"))
encode, decode = publication["encode"], publication["decode"]
readers, run = publication["readers"], publication["run"]
OLD = publication["OLD"]


def build(compiler, work):
    env = dict(os.environ, TMPDIR=str(work), CLANG_MODULE_CACHE_PATH=str(work / "modules"))
    compact = ["--locked", "--bin", "compact"]
    for package, name, args in [
        (PACKAGE, "compact", compact),
        (STORE, "commit", ["--locked", "--bin", "commit"]),
        (STORE, "replay", ["--locked", "--bin", "replay"]),
        (PUBLICATION, "hold", ["reader/hold.alu"]),
    ]:
        subprocess.run([compiler, "build", *args, "-o", work / name], cwd=package, env=env, check=True)
    source = work / "compact.c"
    with source.open("wb") as out:
        subprocess.run([compiler, "dump-c", *compact], cwd=PACKAGE, env=env, stdout=out, check=True)
    subprocess.run(["cc", "-std=c11", "-include", PACKAGE / "faults/io.h", source,
                    "-o", work / "compact-faults"], cwd=work, env=env, check=True)


def check_operations(data, live):
    # Compare the operations in order, independent of how many fit in a frame.
    bodies = bytearray()
    at = 0
    while at < len(data):
        size = int.from_bytes(data[at + 3:at + 5], "big")
        bodies += data[at + 7:at + 7 + size]
        at += size + 12
    assert bodies == b"".join(encode([item])[7:-5] for item in sorted(live.items()))


def grants(root, *operations):
    return {f"ALUNAN_DIR_{op}": f"managed:{root}" for op in ("READ_Store", *operations)}


def verify(work):
    compact = work / "compact"
    root = work / "managed"
    root.mkdir()
    log = root / "store.log"
    read = grants(root)
    publish = grants(root, "CREATE", "RENAME", "SYNC")

    def replay(directory, expected, live):
        assert (directory / "store.log").read_bytes() == expected
        accepted = run(work / "replay", grants(directory), 0, output=expected)
        assert decode(accepted) == live

    def rewrite():
        live = decode(log.read_bytes())
        run(compact, publish, 0)
        data = log.read_bytes()
        replay(root, data, live)
        check_operations(data, live)
        return data

    run(compact, publish, 2)
    assert not list(root.iterdir())
    log.write_bytes(OLD)
    with readers(work, read):
        new = rewrite()
        assert len(new) < len(OLD)
    assert rewrite() == new

    largest = encode([(b"", b"v" * 65530)])
    repeated = encode([(b"\xff", b"old"), (b"a\0", b""), (b"a", b"\0\xff"),
                       (b"\xff", None), (b"\xff", b"\x80")])
    deleted = encode([(b"x", b"")]) + encode([(b"x", None)])
    for source in (b"", deleted, largest):
        log.write_bytes(source)
        rewrite()

    log.write_bytes(repeated + largest)
    data = rewrite()
    assert len(data) > 65547
    transaction = encode([(b"", None), (b"a", b"updated"), (b"x", b"\xff\0")])
    run(work / "commit", grants(root, "APPEND_Store"), 0, transaction)
    replay(root, data + transaction, {b"a": b"updated", b"a\0": b"", b"x": b"\xff\0", b"\xff": b"\x80"})

    log.write_bytes(OLD)
    for missing in publish:
        run(compact, {k: v for k, v in publish.items() if k != missing}, 2)
        assert log.read_bytes() == OLD
    usage = subprocess.run([compact, "extra"], env=publish, capture_output=True, timeout=10)
    assert usage.returncode == 2 and not usage.stdout and log.read_bytes() == OLD

    corrupt = repeated[:-5] + bytes([repeated[-5] ^ 1]) + repeated[-4:]
    for tail, status in [(repeated[:-1], 3), (corrupt + repeated, 4)]:
        log.write_bytes(OLD + tail)
        with log.open("rb") as original:
            run(compact, publish, status)
            assert os.path.samestat(os.fstat(original.fileno()), log.stat())
        assert log.read_bytes() == OLD + tail
        run(work / "replay", read, status, output=OLD)
    assert list(root.iterdir()) == [log]

    for fault, status, visible, sibling in [
        ("read", 2, OLD, None),
        ("read-close", 2, OLD, None),
        ("write", 5, OLD, None),
        ("refuse", 5, OLD, None),
        ("unknown-before", 6, OLD, new),
        ("unknown-after", 6, new, b"other"),
        ("dir-sync", 7, new, None),
        ("dir-close", 8, new, None),
    ]:
        case = work / fault
        case.mkdir()
        (case / "store.log").write_bytes(OLD)
        env = grants(case, "CREATE", "RENAME", "SYNC")
        run(work / "compact-faults", dict(env, STORE_FAULT=fault), status)
        replay(case, visible, decode(OLD))
        others = {p.name: p.read_bytes() for p in case.iterdir() if p.name != "store.log"}
        assert others == ({} if sibling is None else {".alunan-tmp-0": sibling}), fault


if __name__ == "__main__":
    with TemporaryDirectory(dir=PACKAGE) as directory:
        work = Path(directory)
        build(Path(sys.argv[1]).resolve(), work)
        verify(work)
    print("Native store compaction, held readers, publication failures and the next commit passed")
