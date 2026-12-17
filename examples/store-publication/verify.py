"""Check native publication across open readers. SIGKILL tests process loss, not power loss."""

import os
import runpy
import select
import signal
import subprocess
import sys
from contextlib import ExitStack, contextmanager
from functools import partial
from pathlib import Path
from tempfile import TemporaryDirectory, TemporaryFile

PACKAGE = Path(__file__).resolve().parent
STORE = PACKAGE.parent / "store"
oracle = runpy.run_path(str(STORE / "verify.py"))
encode, decode = oracle["encode"], oracle["decode"]

VALUE = bytes(range(256)) * 20
OLD = (encode([(b"k\0", b"first"), (b"x", b"deleted"), (b"", b"")])
       + encode([(b"k\0", VALUE), (b"x", None)]))
NEW = encode([(b"", b""), (b"k\0", VALUE)])
EXPECTED = {b"k\0": VALUE, b"": b""}


def build(compiler, work):
    env = dict(os.environ, TMPDIR=str(work), CLANG_MODULE_CACHE_PATH=str(work / "modules"))
    publish = ["--locked", "--bin", "publish"]
    for package, name, args in [
        (PACKAGE, "publish", publish),
        (STORE, "replay", ["--locked", "--bin", "replay"]),
        (PACKAGE, "hold", ["reader/hold.alu"]),
    ]:
        subprocess.run([compiler, "build", *args, "-o", work / name], cwd=package, env=env, check=True)
    source = work / "publish.c"
    with source.open("wb") as out:
        subprocess.run([compiler, "dump-c", *publish], cwd=PACKAGE, env=env, stdout=out, check=True)
    subprocess.run(["cc", "-std=c11", "-include", PACKAGE / "faults/io.h", source,
                    "-o", work / "publish-faults"], cwd=work, env=env, check=True)


def run(binary, env, status, data=b"", output=b""):
    result = subprocess.run([binary], env=env, input=data, capture_output=True, timeout=10, check=False)
    assert result.returncode == status, (binary.name, env, status, result.returncode, result.stderr)
    assert result.stdout == output, (binary.name, env, "unexpected stdout")
    return result.stdout


def ready(pipe, marker):
    assert select.select([pipe], [], [], 10)[0] and pipe.read(1) == marker, marker


@contextmanager
def readers(work, read):
    with ExitStack() as stack:
        held = []
        for _ in range(2):
            reader = stack.enter_context(subprocess.Popen(
                [work / "hold"], env=read, stdin=subprocess.PIPE, stdout=subprocess.PIPE))
            stack.callback(reader.kill)
            ready(reader.stdout, b"R")
            held.append(reader)
        yield
        for reader in held:
            assert reader.poll() is None, ("reader exited before release", reader.returncode)
            output, _ = reader.communicate(b"G", timeout=10)
            assert reader.returncode == 0, reader.returncode
            assert output == OLD, ("held generation changed", len(OLD), len(output))
            assert decode(output) == EXPECTED


def interrupt(binary, env, reopen):
    with TemporaryFile(dir=binary.parent) as data:
        data.write(NEW)
        data.seek(0)
        with subprocess.Popen([binary], env=env, stdin=data, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE) as writer:
            try:
                ready(writer.stderr, b"K")
                reopen()
            finally:
                writer.kill()
            output, _ = writer.communicate(timeout=10)
            assert writer.returncode == -signal.SIGKILL and not output, env


def verify(work):
    publish = work / "publish"
    observed = work / "publish-faults"
    root = work / "managed"
    root.mkdir()
    log = root / "store.log"
    read = {"ALUNAN_DIR_READ_Store": f"managed:{root}"}
    grants = {f"ALUNAN_DIR_{op}": f"managed:{root}" for op in ("CREATE", "RENAME", "SYNC")}

    def reopen(expected, sibling=None):
        accepted = run(work / "replay", read, 0, output=expected)
        assert log.read_bytes() == expected
        assert decode(accepted) == (EXPECTED if expected else {})
        others = {p.name: p.read_bytes() for p in root.iterdir() if p != log}
        assert others == ({} if sibling is None else {".alunan-tmp-0": sibling}), list(others)

    run(publish, grants, 0, OLD)
    reopen(OLD)
    for key in grants:
        run(publish, {k: v for k, v in grants.items() if k != key}, 2, NEW)
        reopen(OLD)
    damaged = NEW[:-5] + bytes([NEW[-5] ^ 1]) + NEW[-4:]
    for tail, status in [(b"A", 3), (NEW[:-1], 3), (NEW[:-1] + b"?", 4), (damaged + NEW, 4)]:
        run(publish, grants, status, NEW + tail)
        reopen(OLD)

    with readers(work, read):
        run(publish, grants, 0, NEW)
        reopen(NEW)
    run(publish, grants, 0, b"")
    reopen(b"")

    for fault, status, visible, sibling in [
        ("input", 2, OLD, None),
        ("write", 5, OLD, None),
        ("file-sync", 5, OLD, None),
        ("file-close", 5, OLD, None),
        ("refuse", 5, OLD, None),
        ("unknown-before", 6, OLD, NEW),
        ("unknown-after", 6, NEW, b"other"),
        ("dir-sync", 7, NEW, None),
        ("dir-close", 8, NEW, None),
        ("kill-write", -signal.SIGKILL, OLD, NEW[:7]),
        ("kill-file-sync", -signal.SIGKILL, OLD, NEW),
        ("kill-rename", -signal.SIGKILL, NEW, None),
        ("kill-dir-sync", -signal.SIGKILL, NEW, None),
    ]:
        run(publish, grants, 0, OLD)
        env = dict(grants, STORE_FAULT=fault)
        with readers(work, read):
            if status < 0:
                interrupt(observed, env, partial(reopen, visible, sibling))
            else:
                run(observed, env, status, NEW)
            reopen(visible, sibling)
        if sibling is not None:
            (root / ".alunan-tmp-0").unlink()


if __name__ == "__main__":
    with TemporaryDirectory(dir=PACKAGE) as directory:
        work = Path(directory)
        build(Path(sys.argv[1]).resolve(), work)
        verify(work)
    print("Native store publication, held readers and interrupted publication passed")
