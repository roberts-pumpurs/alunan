"""Check the importing caller against independently framed transactions."""

import subprocess
import sys
import zlib
from pathlib import Path
from struct import pack
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/caller"
HISTORY = [
    [(b"k\0", b"\xffv\0"), (b"x", b"")],
    [(b"k\0", None), (b"k\0", b"x"), (b"x", None)],
    [(b"", b"k\0")],
]


def frame(body):
    header = pack(">3sHH", b"AL\x01", len(body), len(body) ^ 0xffff)
    return header + body + pack(">I", zlib.crc32(header + body)) + b"!"


def encode(transaction):
    body = bytearray()
    for key, value in transaction:
        tag = 2 if value is None else 1
        value = value or b""
        body += pack(">BHH", tag, len(key), len(value)) + key + value
    return frame(body)


def sized(data):
    return pack(">H", len(data)) + data


def trace(history, stop):
    events = bytearray()
    end = 0
    for transaction in history:
        end += len(encode(transaction))
        events += pack(">cH", b"T", end)
        for key, value in transaction:
            events += b"D" if value is None else b"P"
            events += sized(key) + sized(value or b"")
    return events + pack(">cH", stop, end)


def cases(frames):
    wire = b"".join(frames)
    ends = [len(b"".join(frames[:i])) for i in range(len(frames) + 1)]
    for cut in range(len(wire) + 1):
        committed = max(i for i, end in enumerate(ends) if end <= cut)
        stop = b"E" if cut == ends[committed] else b"I"
        yield f"cut {cut}", wire[:cut], trace(HISTORY[:committed], stop)

    first, second, third = frames
    corrupt = trace(HISTORY[:1], b"C")
    for pos in range(len(second)):
        changed = bytearray(second)
        changed[pos] ^= 1
        yield f"changed byte {pos}", first + changed + third, corrupt

    valid = pack(">BHH", 1, 1, 0) + b"x"
    for bad in (
        b"",
        valid + b"\x01",
        valid + pack(">BHH", 3, 0, 0),
        valid + pack(">BHH", 2, 0, 1) + b"x",
        valid + pack(">BHH", 1, 65535, 65535),
    ):
        yield f"invalid body {bad!r}", first + frame(bad) + third, corrupt

    wide = [(bytes(range(256)), bytes(reversed(range(256))))]
    yield "two-byte lengths", encode(wide), trace([wide], b"E")


def main(compiler):
    frames = list(map(encode, HISTORY))
    checks = list(cases(frames))
    inputs = b"".join(frames) + pack(">H", len(checks))
    inputs += b"".join(sized(data) + expected for _, data, expected in checks)
    with TemporaryDirectory(dir=PACKAGE) as work:
        binary = Path(work) / "caller"
        subprocess.run([compiler, "build", "--locked", "-o", binary], cwd=CALLER, check=True)
        for engine in ([compiler, "run", "--locked"], [binary]):
            run = subprocess.run(engine, cwd=CALLER, input=inputs, capture_output=True, timeout=90, check=False)
            if run.returncode or run.stdout or run.stderr:
                index = run.returncode - 5
                case = checks[index][0] if 0 <= index < len(checks) else "append or test input"
                raise AssertionError((engine, case, run.returncode, run.stdout, run.stderr))
    cuts = sum(map(len, frames)) + 1
    print(f"Both engines matched {len(frames)} appends, {cuts} cuts and {len(checks) - cuts} other cases")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
