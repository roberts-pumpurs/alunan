"""Run python3 -B examples/task-index/verify.py PATH_TO_ALUNAN [--bench]."""

import argparse
import subprocess
import tomllib
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
from time import perf_counter_ns

PACKAGE = Path(__file__).resolve().parent
TASKS = PACKAGE.parent / "tasks"


def plan(data):
    remaining = tomllib.loads(data.decode())["tasks"]
    done = set()
    output = bytearray()
    while remaining:
        for name, task in remaining.items():
            if done.issuperset(task.get("deps", [])):
                break
        else:
            raise AssertionError("no ready task in a valid fixture")
        del remaining[name]
        done.add(name)
        output.extend(f"{name}\n".encode())
    return 0, bytes(output), b""


def chain(size):
    return "".join(
        f'[tasks.t{n}]\ntool = "true"\n'
        + (f'deps = ["t{n + 1}"]\n' if n + 1 < size else "")
        for n in range(size)
    ).encode()


def wide(size):
    return "".join(
        f'[tasks.t{n}]\ntool = "true"\n'
        + (f'deps = ["t{size - 1}"]\n' if n + 1 < size else "")
        for n in range(size)
    ).encode()


def cases():
    diamond = b'''[tasks.join]
tool = "true"
deps = ["left", "right"]
[tasks.right]
tool = "true"
deps = ["root"]
[tasks.left]
tool = "true"
deps = ["root"]
[tasks.root]
tool = "true"
[tasks.already_ready]
tool = "true"
'''
    ready = '# Rīga\r\n[tasks.ready]\r\ntool = "true"\r\n'.encode()
    full = "".join(f'[tasks.t{n}]\ntool = "true"\n' for n in range(256)).encode()
    for label, data in [
        ("package", (PACKAGE.parent / "task-config" / "tasks.toml").read_bytes()),
        ("declaration order after each completion", diamond),
        ("reverse chain", chain(8)),
        ("wide", wide(8)),
        ("256 tasks", full),
        ("16384 bytes", ready.ljust(16384)),
    ]:
        yield label, data, plan(data)

    prefix = ready + b'[tasks.next]\ntool = "true"\n'
    cycle = b'''deps = ["mid"]
[tasks.mid]
tool = "true"
deps = ["end"]
[tasks.end]
tool = "true"
deps = ["ready", "next"]
'''
    for label, suffix, message, marker in [
        ("duplicate task", b'[tasks.ready]\ntool = "true"', "duplicate task", b"[tasks.ready]"),
        ("duplicate edge", b'deps = ["ready", "ready"]', "duplicate dependency", b"ready"),
        ("unknown", b'deps = ["ready", "absent"]', "unknown dependency", b"absent"),
        ("self cycle", b'deps = ["next"]', "dependency cycle", b"next"),
        ("longer cycle", cycle, "dependency cycle", b"next"),
    ]:
        data = prefix + suffix
        offset = data.rindex(marker)
        yield label, data, (1, b"", f"{message} at byte {offset}\n".encode())

    yield "257 tasks", full + ready, (2, b"", b"manifest exceeds 256 tasks\n")
    yield "16385 bytes", ready.ljust(16385), (2, b"", b"cannot read manifest within 16384 bytes\n")


def run(command, data):
    return subprocess.run(command, cwd=PACKAGE, input=data, capture_output=True, timeout=60)


def check(label, result, expected):
    actual = result.returncode, result.stdout, result.stderr
    if actual != expected:
        raise AssertionError(f"{label} {result.args} expected {expected!r}, got {actual!r}")


def benchmark(binary):
    command = [binary]
    print("graph tasks median_ms min_ms max_ms samples_ms")
    for size in (8, 16, 32, 64, 128, 256):
        for graph in (chain, wide):
            data = graph(size)
            expected = plan(data)
            label = f"{graph.__name__} {size}"
            check(label, run(command, data), expected)
            samples = []
            for _ in range(5):
                start = perf_counter_ns()
                result = run(command, data)
                samples.append((perf_counter_ns() - start) / 1e6)
                check(label, result, expected)
            summary = [median(samples), min(samples), max(samples)]
            print(label, *(f"{ms:.3f}" for ms in summary + samples), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("--bench", action="store_true", help="also time native preview")
    args = parser.parse_args()
    compiler = args.compiler.resolve()
    with TemporaryDirectory(dir=PACKAGE) as work:
        original = Path(work) / "tasks"
        preview = Path(work) / "preview"
        for package, binary in [(TASKS, original), (PACKAGE, preview)]:
            subprocess.run(
                [compiler, "build", "--locked", "--bin", binary.name, "-o", binary],
                cwd=package, check=True,
            )
        direct = [compiler, "run", "--locked", "--bin", "preview"]
        for count, (label, data, expected) in enumerate(cases(), 1):
            for command in ([original], [preview], direct):
                check(label, run(command, data), expected)
        print(f"Native tasks, native preview and alunan run passed {count} cases.")
        if args.bench:
            benchmark(preview)


if __name__ == "__main__":
    main()
