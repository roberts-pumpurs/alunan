"""Record store-log reads in native code and check every byte in the interpreter."""

import os
import runpy
import shutil
import subprocess
from io import BytesIO
from itertools import accumulate
from pathlib import Path
from struct import unpack

PACKAGE = Path(__file__).resolve().parents[1] / "examples/store-log"
CALLER = PACKAGE / "tests/trace"
VERIFY = runpy.run_path(str(PACKAGE / "verify.py"))
HISTORY = VERIFY["HISTORY"]
STOPS = {b"E": "end", b"I": "incomplete", b"C": "corrupt"}


def cases(wire, ends):
    for size in range(len(wire) + 1):
        steps = [(end, ops) for end, ops in zip(ends, HISTORY) if end <= size]
        end = steps[-1][0] if steps else 0
        stop = "end" if size == end else "incomplete"
        yield wire[:size], None, (steps, stop, end, stop)

    damaged = bytearray(wire)
    damaged[ends[1] - 1] ^= 1
    yield bytes(damaged), 1, ([(ends[0], HISTORY[0])], "corrupt", ends[0], "corrupt")


def read_trace(stream):
    def number():
        return unpack(">H", stream.read(2))[0]

    steps = []
    tag = stream.read(1)
    while tag == b"T":
        end = number()
        ops = []
        tag = stream.read(1)
        while tag in (b"P", b"D"):
            key = stream.read(number())
            value = stream.read(number())
            if tag == b"D" and value:
                raise AssertionError("delete with a value")
            ops.append((key, None if tag == b"D" else value))
            tag = stream.read(1)
        steps.append((end, ops))
    read_stop = STOPS[tag]
    recover_end = number()
    recover_stop = STOPS[stream.read(1)]
    return steps, read_stop, recover_end, recover_stop


def packet(data):
    return bytes([len(data)]) + data


def record(compiler, caller, binary, inputs):
    subprocess.run([compiler, "build", "--locked", "--bin", "record", "-o", binary],
                   cwd=caller, check=True)
    return subprocess.run([binary], cwd=caller, input=inputs, stdout=subprocess.PIPE,
                          timeout=90, check=True).stdout


def replay(compiler, inputs, status):
    # Importing Stdout selects native code. Disable tool lookup to catch fallback.
    run = subprocess.run([compiler, "run", "--locked", "--bin", "replay"],
                         cwd=CALLER, env=dict(os.environ, PATH="/nonexistent"),
                         input=inputs, capture_output=True, timeout=90)
    if run.returncode != status or run.stdout or run.stderr:
        raise AssertionError(("interpreter", status, run.returncode, run.stdout, run.stderr))


def mutated_trace(compiler, work, wire, ends):
    mutant = shutil.copytree(PACKAGE, work / "mutant", ignore=shutil.ignore_patterns("target"))
    decoder = mutant / "src/decode.alu"
    source = decoder.read_text()
    if source.count("Kind.Delete") != 1:
        raise AssertionError("expected one delete in the decoder")
    decoder.write_text(source.replace("Kind.Delete", "Kind.Put"))
    raw = record(compiler, mutant / "tests/trace", work / "record-mutant", packet(wire))
    stream = BytesIO(raw)
    observed = read_trace(stream)
    changed = [
        (end, [(key, b"" if value is None else value) for key, value in ops])
        for end, ops in zip(ends, HISTORY)
    ]
    if stream.read() or observed != (changed, "end", len(wire), "end"):
        raise AssertionError(("mutant", observed))
    replay(compiler, packet(wire) + raw, 2)
    return observed


def capture(compiler: Path, work: Path):
    """Return each engine's steps, terminal read stop, recovery end and recovery stop."""
    compiler = compiler.resolve()
    work = work.resolve()
    frames = list(map(VERIFY["encode"], HISTORY))
    wire = b"".join(frames)
    ends = list(accumulate(map(len, frames)))
    checks = list(cases(wire, ends))
    inputs = b"".join(packet(data) for data, _, _ in checks)
    raw = record(compiler, CALLER, work / "record", inputs)
    stream = BytesIO(raw)
    transcript = bytearray()
    results = []
    for data, damage, expected in checks:
        start = stream.tell()
        observed = read_trace(stream)
        if observed != expected:
            raise AssertionError(("native", len(data), damage, observed, expected))
        transcript += packet(data) + raw[start:stream.tell()]
        results.append((len(data), damage, observed, False))
    if stream.read():
        raise AssertionError("extra native output")
    # Each input precedes the exact output the interpreter must reproduce.
    replay(compiler, transcript, 0)
    traces = [(engine, *result) for engine in ("native", "interpreter") for result in results]

    mutant = mutated_trace(compiler, work, wire, ends)
    traces.append(("native", len(wire), None, mutant, True))
    return traces
