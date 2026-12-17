"""Run ALUNAN=... python3 scripts/mlir/check.py OUT after object.py."""

import json
import os
import random
import sys
from pathlib import Path

sys.dont_write_bytecode = True
from object import run

HERE = Path(__file__).resolve().parent
ALUNAN = os.environ["ALUNAN"]
CLANG = ("clang", "-arch", "arm64", "-mmacosx-version-min=11.0")


def record(key, payload):
    return len(payload).to_bytes(2, "big") + key + payload


def check(out):
    driver = out / "check.o"
    binary = out / "check"
    run("driver", *CLANG, "-std=c11", "-O2", "-c", HERE / "check.c", "-o", driver)
    run("link", *CLANG, driver, out / "mask.o", "-o", binary)

    fixture = HERE / "check.alu"
    generated = out / "reference.c"
    generated.write_bytes(run("dump-c", ALUNAN, "dump-c", fixture))
    run("compile-c", *CLANG, "-std=c11", "-O2", "-c", generated, "-o", out / "reference.o")
    run("link-c", *CLANG, out / "reference.o", "-o", out / "reference")
    run("codecs", ALUNAN, "run", HERE.parents[1] / "tests/library/codecs.alu")

    key = bytes.fromhex("37 fa 21 3d")
    rng = random.Random(254)
    frame = rng.randbytes(16385)
    short = frame[:37]
    frames = [(key, b"Hello")]
    frames.extend((rng.randbytes(4), rng.randbytes(n)) for n in (*range(66), 16383, 16384))
    frames.extend([(key, frame), (key, short), (b"\x00\xff\x80\x01", short)])
    data = b"".join(record(k, payload) for k, payload in frames)

    # Compare each pair of kernel calls against one uninterrupted xorCycle.
    for payload, split in ((frame, 16384), (short, 5)):
        phase = split % 4
        data += record(key, payload[:split]) + record(key[phase:] + key[:phase], payload[split:])
        frames.append((key, payload))

    result = run("kernel", binary, data=data)
    comparison = bytearray()
    at = 0
    for k, payload in frames:
        end = at + len(payload)
        comparison += record(k, payload) + result[at:end]
        at = end
    if len(result) != at:
        raise SystemExit(f"kernel returned {len(result)} bytes, expected {at}")
    run("interpreter", ALUNAN, "run", fixture, data=comparison)
    run("optimized-c", out / "reference", data=comparison)

    reset = record(key, short[:5]) + record(key, short[5:])
    wrong = run("reset-after-five", binary, data=reset)
    run("reject-reset", out / "reference", data=record(key, short) + wrong, expected_status=7)
    print(json.dumps({"frames": len(frames), "compared_bytes": at, "phase_mutation": "detected"}))


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve())
