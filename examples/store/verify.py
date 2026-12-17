"""Check managed commits and replay against an independent ADR 0600 history."""

import os
import re
import signal
import subprocess
import sys
import zlib
from pathlib import Path
from struct import pack, unpack_from
from tempfile import TemporaryDirectory, TemporaryFile

PACKAGE = Path(__file__).resolve().parent
HISTORY = [
    [(b"k\0", b"old\xff"), (b"x", b""), (b"", bytes(range(256)))],
    [(b"k\0", None), (b"k\0", b"new"), (b"x", None)],
    [(b"", None), (b"k\0", b""), (b"\xff", b"AL\x01\0!")],
    [(b"", b"v" * 65530)],
    [(b"", None)],
]


def frame(body):
    header = pack(">3sHH", b"AL\x01", len(body), 65535 - len(body))
    return header + body + pack(">I", zlib.crc32(header + body)) + b"!"


def encode(batch):
    body = bytearray()
    for key, value in batch:
        tag = 2 if value is None else 1
        value = value or b""
        body += pack(">BHH", tag, len(key), len(value)) + key + value
    return frame(body)


def decode(prefix):
    state = {}
    pos = 0
    while pos < len(prefix):
        magic, size, inverse = unpack_from(">3sHH", prefix, pos)
        assert magic == b"AL\x01" and size >= 5 and size + inverse == 65535
        end = pos + 7 + size
        crc, commit = unpack_from(">Ic", prefix, end)
        assert crc == zlib.crc32(prefix[pos:end]) and commit == b"!"
        pos += 7
        while pos < end:
            tag, k, v = unpack_from(">BHH", prefix, pos)
            pos += 5
            assert pos + k + v <= end
            key = prefix[pos:pos + k]
            pos += k
            if tag == 1:
                state[key] = prefix[pos:pos + v]
            else:
                assert tag == 2 and v == 0
                state.pop(key, None)
            pos += v
        pos = end + 5
    return state


def build(compiler, work, name):
    args = ["--locked", "--bin", name]
    env = dict(os.environ, TMPDIR=str(work), CLANG_MODULE_CACHE_PATH=str(work / "modules"))
    subprocess.run([compiler, "build", *args, "-o", work / name], cwd=PACKAGE, env=env, check=True)
    source = work / f"{name}.c"
    with source.open("wb") as out:
        subprocess.run([compiler, "dump-c", *args], cwd=PACKAGE, env=env, stdout=out, check=True)
    subprocess.run(
        ["cc", "-std=c11", "-include", PACKAGE / "faults/io.h", source, "-o", work / f"{name}-faults"],
        cwd=work, env=env, check=True,
    )


def run(binary, grants, status, data=b"", output=b"", fault=None, events=None):
    with TemporaryFile(dir=binary.parent) as trace:
        env = grants
        if fault:
            binary = binary.with_name(binary.name + "-faults")
            env = dict(grants, STORE_FAULT=fault, STORE_TRACE=str(trace.fileno()))
        result = subprocess.run(
            [binary], cwd=binary.parent, env=env, input=data, capture_output=True,
            pass_fds=(trace.fileno(),) if fault else (), timeout=10,
        )
        trace.seek(0)
        observed = trace.read()
    case = (binary.name, fault, len(data), result.stderr)
    if result.returncode != status:
        raise AssertionError((case, "expected exit", status, "got", result.returncode, observed))
    if result.stdout != output:
        offset = next((i for i, (a, b) in enumerate(zip(output, result.stdout)) if a != b),
                      min(len(output), len(result.stdout)))
        raise AssertionError((case, "stdout differs at byte", offset))
    if fault and not re.fullmatch(events, observed):
        raise AssertionError((case, "expected I/O", events, "got", observed))
    return result.stdout


def verify(work):
    commit, replay = work / "commit", work / "replay"
    root = work / "managed"
    root.mkdir()
    log = root / "store.log"
    read = {"ALUNAN_DIR_READ_Store": f"managed:{root}"}
    append = {"ALUNAN_DIR_APPEND_Store": f"managed:{root}"}
    both = {**read, **append}
    frames = list(map(encode, HISTORY))
    first, second, third, largest, _ = frames

    def reopen(count, status=0, tail=b""):
        prefix = b"".join(frames[:count])
        assert log.read_bytes() == prefix + tail
        accepted = run(replay, read, status, output=prefix)
        expected = {}
        for batch in HISTORY[:count]:
            for key, value in batch:
                if value is None:
                    expected.pop(key, None)
                else:
                    expected[key] = value
        assert decode(accepted) == expected
        assert log.read_bytes() == prefix + tail

    run(commit, both, 2, first)
    run(replay, read, 2)
    assert not log.exists()
    with log.open("xb") as file:
        os.fsync(file.fileno())
    directory = os.open(root, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(directory)
    finally:
        os.close(directory)
    reopen(0)
    for count, transaction in enumerate(frames, 1):
        run(commit, both, 0, transaction)
        reopen(count)

    log.write_bytes(first)
    for grants in ({}, read, append):
        run(commit, grants, 2, second)
        assert log.read_bytes() == first
    run(replay, {}, 2)
    run(replay, append, 2)

    corrupt = [
        b"X", b"AL\x02", second[:5] + b"\0",
        second[:-5] + bytes([second[-5] ^ 1]) + second[-4:],
        second[:-1] + b"?",
        frame(b""),
        frame(pack(">BHH", 3, 0, 0)),
        frame(pack(">BHH", 2, 0, 1) + b"x"),
        frame(pack(">BHH", 1, 1, 0)),
        frame(second[7:14] + b"\x01"),
    ]
    for bad in [b"", second[:-1], second + third, second + b"A", largest + b"x", *corrupt]:
        run(commit, both, 2, bad)
        assert log.read_bytes() == first

    def refuse(tail, status):
        reopen(1, status, tail)
        run(commit, both, status, third)
        assert log.read_bytes() == first + tail

    for cut in range(1, len(second)):
        log.write_bytes(first + second[:cut])
        refuse(second[:cut], 3)
    for damaged in corrupt:
        log.write_bytes(first + damaged + third)
        refuse(damaged + third, 4)

    log.write_bytes(first)
    run(replay, read, 2, fault="read", events=b"R")
    run(replay, read, 2, fault="output", events=b"O")
    for fault, events in [("read", b"R"), ("read-close", b"R"), ("eof", b"E")]:
        run(commit, both, 2, second, fault=fault, events=events)
        assert log.read_bytes() == first

    # W is a real write, F a failed write, Z zero progress, S sync and C close.
    killed = -signal.SIGKILL
    for fault, status, events, stored in [
        ("short", 0, b"W{2,}SC", second),
        ("zero", 5, b"ZC", b""),
        ("partial", 5, b"W+FC", second[:14]),
        ("sync", 5, b"W+SC", second),
        ("close", 5, b"W+SC", second),
        ("dir-close", 2, b"W+SCD+", second),
        ("kill-partial", killed, b"W+", second[:14]),
        ("kill-before-sync", killed, b"W+", second),
        ("kill-whole", killed, b"W+SC", second),
    ]:
        log.write_bytes(first)
        run(commit, both, status, second, fault=fault, events=events)
        if stored and stored != second:
            refuse(stored, 3)
        else:
            reopen(2 if stored else 1)


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as directory:
        work = Path(directory)
        for name in ("commit", "replay"):
            build(compiler, work, name)
        verify(work)
    print("Managed store commits, replay and interrupted appends passed")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
