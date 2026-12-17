"""Run python3 -B verify_run.py /absolute/path/to/alunan."""

import json
import os
import signal
import subprocess
import sys
import time
from contextlib import suppress
from pathlib import Path
from reprlib import repr as brief
from shutil import which
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
CONFIG = PACKAGE.parent / "task-config"
MANIFEST = (CONFIG / "tasks.toml").read_bytes()
PROBE = {
    "ALUNAN_TOOLS": "1",
    "ALUNAN_TOOL_probe": sys.executable,
    "ALUNAN_ARGV_probe": "all",
}


def task(name, status=0, deps=(), *, tool="probe"):
    args = ["-B", "../run_probe.py", name, str(status)]
    return (
        f'[tasks.{name}]\ntool = "{tool}"\n'
        f'args = {json.dumps(args)}\ndeps = {json.dumps(deps)}\n'
    ).encode()


DIAMOND = (
    task("join", deps=["left", "right"])
    + task("right", deps=["root"])
    + task("left", deps=["root"])
    + task("root")
)


def expect(label, actual, expected):
    if actual != expected:
        raise AssertionError(f"{label}: expected {brief(expected)}, got {brief(actual)}")


def invoke(binary, cwd, data, grants, status):
    result = subprocess.run(
        [binary], input=data, capture_output=True, cwd=cwd, env=grants, timeout=60
    )
    expect(
        f"{binary.name} exit for {data[:48]!r}, stderr {result.stderr[:120]!r}",
        result.returncode, status,
    )
    return result.stdout, result.stderr


def preview(binary):
    for data, order in [
        (MANIFEST, b"check\nformat\nlint\ntest\n"),
        (DIAMOND, b"root\nright\nleft\njoin\n"),
    ]:
        expect("grant-free preview", invoke(binary, CONFIG, data, {}, 0), (order, b""))


def package(binary, compiler, **extra_grants):
    commands = [
        ["check", "--locked"], ["fmt", "--check"], ["lint", "--locked"], ["test", "--locked"],
    ]
    out, err = b"", b""
    for args in commands:
        direct = subprocess.run(
            [compiler, *args], cwd=CONFIG, env={}, stdin=subprocess.DEVNULL,
            capture_output=True, timeout=60, check=True,
        )
        out += direct.stdout
        err += direct.stderr
    grants = {"ALUNAN_TOOLS": "1", "ALUNAN_TOOL_alunan": compiler, "ALUNAN_ARGV_alunan": "all"}
    grants.update(extra_grants)
    expect("package streams", invoke(binary, CONFIG, MANIFEST, grants, 0), (out, err))
    grants["ALUNAN_TOOL_alunan"] = which("echo")
    order = b"".join((" ".join(args) + "\n").encode() for args in commands)
    expect("package launch order", invoke(binary, CONFIG, MANIFEST, grants, 0), (order, b""))


def environment(binary, work):
    data = b'''[tasks.explicit]
tool = "env"
env = ["LABEL=two words"]
[tasks.absent]
tool = "env"
'''
    grants = {"ALUNAN_TOOLS": "1", "ALUNAN_TOOL_env": which("env"), "ALUNAN_ENV_env": "all"}
    expect("child environments", invoke(binary, work, data, grants, 0), (b"LABEL=two words\n", b""))


def probes(binary, work):
    launches = work / "launches"

    def run(data, order, status, grants=PROBE):
        launches.write_bytes(b"")
        streams = invoke(binary, work, data, grants, status)
        expect("launch order", launches.read_text().splitlines(), order)
        return streams

    failed = (
        task("join", deps=["blocked"])
        + task("blocked", deps=["fail"])
        + task("fail", 37)
        + task("independent", 19)
        + task("last")
    )
    for data, order, status in [
        (DIAMOND, ["root", "right", "left", "join"], 0),
        (failed, ["fail", "independent", "last"], 37),
    ]:
        out, err = run(data, order, status)
        expect("stdout", out, b"".join(name.encode() + b"\0" for name in order))
        expect("stderr", err, b"".join(name.encode() + b"\xff" for name in order))

    first = task("first")
    for bad in [
        b'[tasks.broken]\nargs = ["missing tool"]\n',
        task("broken", deps=["unknown"]),
        task("broken", deps=["first", "first"]),
        task("broken", deps=["broken"]),
        task("broken") + b'env = ["X=one", "X=two"]\n',
    ]:
        out, _ = run(first + bad, [], 1)
        expect("invalid manifest stdout", out, b"")

    expect("missing ALUNAN_TOOLS", run(first, [], 2, {}), (b"", b""))
    errors = set()
    for grants, message in [
        ({"ALUNAN_TOOLS": "1", "ALUNAN_TOOL_probe": sys.executable}, b"denied"),
        (dict(PROBE, ALUNAN_TOOL_probe=work / "missing"), b"start"),
    ]:
        out, err = run(first + task("queued"), [], 2, grants)
        expect("launch failure stdout", out, b"")
        if message not in err:
            raise AssertionError(f"expected {message!r} in {err!r}")
        errors.add(err)
    expect("distinct denial and launch errors", len(errors), 2)
    expect("child exit 127", run(task("child", 127), ["child"], 127), (b"child\0", b"child\xff"))

    for name, status in [("full", 0), ("stdout", 0), ("stderr", 0), ("both", 37)]:
        out, err = run(task(name, status) + task("short"), [name, "short"], status)
        expect(f"{name} stdout", out, b"\0o" * 8192 + b"short\0")
        messages = b"".join(
            f"{stream} truncated\n".encode() for stream in ("stdout", "stderr")
            if name in (stream, "both")
        )
        expect(f"{name} stderr", err, b"\xffe" * 8192 + messages + b"short\xff")


def cancellation(binary, work, active=("wait",), grants=PROBE):
    launches = work / "launches"
    launches.write_bytes(b"")
    manifest = work / "cancel.toml"
    manifest.write_bytes(b"".join(task(name) for name in active) + task("queued"))
    pids = [work / (name + ".pid") for name in active]
    with manifest.open("rb") as source, subprocess.Popen(
        [binary], cwd=work, env=grants, stdin=source, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        start_new_session=True,
    ) as runner:
        try:
            deadline = time.monotonic() + 10
            while not all(pid.exists() for pid in pids):
                if runner.poll() is not None or time.monotonic() >= deadline:
                    raise AssertionError(f"child did not start, runner exit {runner.poll()}")
                time.sleep(0.01)
            children = [int(pid.read_text()) for pid in pids]
            expect("distinct child PIDs", len(set(children)), len(active))
            for child in children:
                os.kill(child, 0)
            runner.send_signal(signal.SIGINT)
            out, err = runner.communicate(timeout=10)
            expect(f"SIGINT exit, stderr {err!r}", runner.returncode, 130)
            expect("SIGINT stdout", out, b"")
            expect("SIGINT launches", sorted(launches.read_text().splitlines()), sorted(active))
            for child in children:
                try:
                    os.kill(child, 0)
                except ProcessLookupError:
                    continue
                raise AssertionError(f"runner exited without reaping child {child}")
        except BaseException:
            with suppress(ProcessLookupError):
                os.killpg(runner.pid, signal.SIGKILL)
            raise


def main(compiler):
    if not compiler.is_absolute():
        raise SystemExit("pass the absolute path to alunan")
    with TemporaryDirectory(dir=PACKAGE) as directory:
        work = Path(directory)
        for name in ("tasks", "run"):
            subprocess.run(
                [compiler, "build", "--locked", "--bin", name, "-o", work / name],
                cwd=PACKAGE, check=True,
            )
        preview(work / "tasks")
        package(work / "run", compiler)
        environment(work / "run", work)
        probes(work / "run", work)
        cancellation(work / "run", work)
    print("Native preview, package execution, task failures, capture and cancellation passed.")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
