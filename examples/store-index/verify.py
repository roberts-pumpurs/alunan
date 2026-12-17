"""Compare the external store_index caller with a dictionary of the latest puts."""

import subprocess
import sys
import zlib
from pathlib import Path
from struct import pack
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/caller"
HISTORY = [
    [(b"\xff", b"v"), (b"a\0", b""), (b"", b"\xff"), (b"a", b"1")],
    [(b"a", b"2"), (b"", None), (b"\x80", b"v"), (b"a", b"2")],
    [(b"a\0", None), (b"gone", None), (b"", b""), (b"\xff", None)],
    [(b"\xff", b"\x80\0"), (b"a", None), (b"a", b"3")],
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


def replay(history):
    live = {}
    end = 0
    for transaction in history:
        at = end + 7
        for key, value in transaction:
            start = at + 5
            middle = start + len(key)
            at = middle + len(value or b"")
            if value is None:
                live.pop(key, None)
            else:
                live[key] = (start, middle, middle, at)
        end = at + 5
    return end, live


def sized(data):
    return pack(">H", len(data)) + data


def expected(history, stop):
    end, live = replay(history)
    probes = {key for transaction in HISTORY + history for key, _ in transaction}
    probes.update([b"a\0x", b"\x7f", b"\xff\0"])
    misses = sorted(probes - live.keys())
    result = stop + pack(">HH", end, len(live))
    for key in sorted(live):
        result += sized(key) + pack(">4H", *live[key])
    result += pack(">H", len(misses))
    return result + b"".join(map(sized, misses))


def cases():
    frames = list(map(encode, HISTORY))
    wire = b""
    for i, encoded in enumerate(frames):
        yield f"clean {i}", wire, expected(HISTORY[:i], b"E")
        torn = expected(HISTORY[:i], b"I")
        for cut in range(1, len(encoded)):
            yield f"cut {len(wire) + cut}", wire + encoded[:cut], torn
        wire += encoded
    yield "clean end", wire, expected(HISTORY, b"E")

    first, second, third = frames[:3]
    corrupt = expected(HISTORY[:1], b"C")
    bad_crc = bytearray(second)
    bad_crc[-2] ^= 1
    yield "bad CRC", first + bad_crc + third, corrupt
    bad_op = second[7:-5] + pack(">BHH", 2, 0, 1) + b"x"
    yield "delete with value", first + frame(bad_op) + third, corrupt

    descending = [(bytes([i]), b"") for i in reversed(range(10))]
    for name, history in [
        ("remove alternate keys", [descending, [(key, None) for key, _ in descending[::2]]]),
        ("delete all", [[(b"k", b"1"), (b"k", None)]]),
        ("wide offsets", [[(bytes(range(256)), b"v" * 256), (b"a", b"")]]),
    ]:
        yield name, b"".join(map(encode, history)), expected(history, b"E")


def main(compiler):
    checks = list(cases())
    inputs = pack(">H", len(checks))
    inputs += b"".join(sized(data) + result for _, data, result in checks)
    with TemporaryDirectory(dir=PACKAGE) as work:
        binary = Path(work) / "caller"
        subprocess.run([compiler, "build", "--locked", "-o", binary], cwd=CALLER, check=True)
        for engine in ([compiler, "run", "--locked"], [binary]):
            run = subprocess.run(engine, cwd=CALLER, input=inputs, capture_output=True, timeout=90, check=False)
            if run.returncode or run.stdout or run.stderr:
                index = run.returncode - 5
                case = checks[index][0] if 0 <= index < len(checks) else "test input"
                raise AssertionError((engine, case, run.returncode, run.stdout, run.stderr))
    print(f"Both engines matched Python dictionary replay for {len(checks)} cases")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
