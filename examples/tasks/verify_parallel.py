"""Run python3 -B verify_parallel.py /absolute/path/to/alunan."""

import os
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from verify_run import DIAMOND, PACKAGE, PROBE, cancellation, expect, invoke, package, task

GRANTS = {
    **PROBE,
    "ALUNAN_PARALLEL_TOOLS": "1",
    "ALUNAN_ENV_probe": "all",
    "ALUNAN_TOOL_other": sys.executable,
    "ALUNAN_ARGV_other": "all",
    "ALUNAN_ENV_other": "all",
}


def overlap(binary, work):
    os.mkfifo(work / "peer")
    early = task("early", 127, ["root"]) + b'env = ["EXTRA=stdout"]\n'
    late = task("late", 37, ["root"], tool="other") + b'env = ["EXTRA=stderr"]\n'
    early_out = b"\0e" * 8192
    late_out = b"\0l" * 8192
    early_err = b"\xffe" * 8192 + b"stdout truncated\n"
    late_err = b"\xffl" * 8192 + b"stderr truncated\n"
    for pair, status, out, err in [
        (early + late, 127, early_out + late_out, early_err + late_err),
        (late + early, 37, late_out + early_out, late_err + early_err),
    ]:
        data = task("join", deps=["early", "late"]) + pair + task("root")
        stdout, stderr = invoke(binary, work, data, GRANTS, status)
        expect("pair stdout", stdout, b"root\0" + out)
        expect("pair stderr", stderr, b"root\xff" + err)


def graph(binary, work):
    launches = work / "launches"
    left = task("left", 23)
    right = task("right")
    dependents = (
        task("join", deps=["blocked"])
        + task("blocked", deps=["left"])
        + task("next", 19, deps=["right"])
    )
    for data, order, status in [
        (DIAMOND, ["root", "right", "left", "join"], 0),
        (task("blocked", deps=["solo"]) + task("solo", 127), ["solo"], 127),
        (dependents + left + right + task("free"), ["left", "right", "next", "free"], 23),
        (dependents + right + left + task("free"), ["right", "left", "next", "free"], 23),
    ]:
        launches.write_bytes(b"")
        out, err = invoke(binary, work, data, GRANTS, status)
        expect("launched tasks", sorted(launches.read_text().splitlines()), sorted(order))
        expect("claim order stdout", out, b"".join(name.encode() + b"\0" for name in order))
        expect("claim order stderr", err, b"".join(name.encode() + b"\xff" for name in order))


def faults(binary, work):
    first = task("first")
    second = task("second", tool="other") + b'env = ["LABEL=two words"]\n'
    queued = task("queued")
    launches = work / "launches"

    def rejected(data, grants, status, message):
        launches.write_bytes(b"")
        expect("rejected manifest", invoke(binary, work, data, grants, status), (b"", message))
        expect("no launches", launches.read_bytes(), b"")

    for bad, message in [
        (b'[tasks.bad]\nargs = ["missing tool"]\n', b"invalid manifest\n"),
        (task("bad", deps=["unknown"]), b"invalid task graph\n"),
        (task("bad", deps=["first"]) + b'env = ["X=a", "X=b"]\n', b"invalid tool request\n"),
    ]:
        rejected(first + second + bad, GRANTS, 1, message)

    data = first + second + queued
    for grant, message in [
        ("ALUNAN_TOOLS", b""),
        ("ALUNAN_PARALLEL_TOOLS", b""),
        ("ALUNAN_TOOL_other", b"tool grant denied\n"),
        ("ALUNAN_ARGV_other", b"tool grant denied\n"),
        ("ALUNAN_ENV_other", b"tool grant denied\n"),
    ]:
        grants = GRANTS.copy()
        del grants[grant]
        rejected(data, grants, 2, message)

    missing = dict(GRANTS, ALUNAN_TOOL_other=work / "missing")
    for pair in (first + second, second + first):
        launches.write_bytes(b"")
        streams = invoke(binary, work, pair + queued, missing, 2)
        expect("launch error", streams, (b"", b"cannot start tool\n"))
        started = launches.read_text().splitlines()
        if started not in ([], ["first"]):
            raise AssertionError(f"unexpected launches on start error: {started!r}")


def main(compiler):
    if not compiler.is_absolute():
        raise SystemExit("pass the absolute path to alunan")
    with TemporaryDirectory(dir=PACKAGE) as directory:
        work = Path(directory)
        binary = work / "parallel"
        subprocess.run(
            [compiler, "build", "--locked", "--bin", "parallel", "-o", binary],
            cwd=PACKAGE, check=True,
        )
        package(binary, compiler, ALUNAN_PARALLEL_TOOLS="1")
        overlap(binary, work)
        graph(binary, work)
        faults(binary, work)
        cancellation(binary, work, ("wait", "wait2"), GRANTS)
    print("Native parallel package, overlap, output, task failures, grants and cancellation passed.")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
