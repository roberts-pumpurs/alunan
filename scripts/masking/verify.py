"""Compare checked xorCycle and optional alunan_xor4 objects with frame bytes."""

import argparse
import os
import random
import struct
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
SOURCE = HERE / "mask.alu"


def frame(key, payload, *cuts):
    # Compute the whole frame before splitting it into zero-phase calls.
    expected = bytes(b ^ key[i % len(key)] for i, b in enumerate(payload))
    start = 0
    for end in (*cuts, len(payload)):
        phase = start % len(key)
        rotated = key[phase:] + key[:phase]
        yield rotated, payload[start:end], expected[start:end]
        start = end


def cases():
    yield bytes.fromhex("37 fa 21 3d"), b"Hello", bytes.fromhex("7f 9f 4d 51 58")
    rng = random.Random(254)
    for n in (*range(66), 16383, 16384, 16385):
        key = rng.randbytes(4)
        data = rng.randbytes(n)
        yield from frame(key, data)
        for phase in (1, 2, 3):
            yield from frame(key, rng.randbytes(phase) + data, phase)
        if n == 16385:
            yield from frame(key, data, 16384)
    key = bytes.fromhex("80 ff 00 7e")
    data = bytes(range(255, 190, -1))
    yield from frame(key, data, 5)
    yield from frame(key, data[:5])
    yield from frame(bytes.fromhex("92 01 a3 04"), data[5:])
    for size in (1, 3, 5):
        yield from frame(rng.randbytes(size), data)


def batch(calls):
    """Both drivers read a big-endian count, then a header and two copies
    of the key and padded buffer per call. Only the second payload is masked.
    """
    rng = random.Random(6455)
    result = bytearray(struct.pack(">H", len(calls)))
    for index, (key, payload, expected) in enumerate(calls):
        prefix = rng.randbytes(1 + index % 16)
        suffix = rng.randbytes(16)
        result += struct.pack(">BBH", len(key), len(prefix), len(payload))
        result += key + prefix + payload + suffix
        result += key + prefix + expected + suffix
    return result


def verify(name, command, env, data):
    run = subprocess.run(command, input=data, capture_output=True, env=env, check=False, timeout=60)
    if run.returncode or run.stdout or run.stderr:
        raise SystemExit(
            f"{name} failed with status {run.returncode}, "
            f"stdout {run.stdout!r}, stderr {run.stderr!r}"
        )
    print(f"{name} passed {int.from_bytes(data[:2], 'big')} calls", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("alunan")
    parser.add_argument("objects", type=Path, nargs="*")
    args = parser.parse_args()
    alunan = Path(args.alunan).resolve()
    calls = list(cases())
    data = batch(calls)
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as temp:
        exe = Path(temp) / "mask"
        env = dict(
            os.environ, HOME=temp, TMPDIR=temp, CLANG_MODULE_CACHE_PATH=temp, XCRUN_NO_CACHE="1"
        )
        subprocess.run([alunan, "check", SOURCE], check=True, env=env)
        # Native services would make run invoke the compiler a second time.
        verify("interpreter", [alunan, "run", SOURCE], dict(env, PATH=temp), data)
        subprocess.run([alunan, "build", SOURCE, "-o", exe], check=True, env=env)
        verify("native", [exe], env, data)
        four = batch([call for call in calls if len(call[0]) == 4])
        for obj in args.objects:
            subprocess.run(
                ["clang", "-std=c11", "-O2", HERE / "verify.c", obj, "-o", exe],
                check=True,
                env=env,
            )
            verify(obj, [exe], env, four)


if __name__ == "__main__":
    main()
