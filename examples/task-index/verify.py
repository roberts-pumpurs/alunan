"""Check the tasks command and an external task_index caller against Python expectations."""

import argparse
import subprocess
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
from time import perf_counter_ns

import tomllib

PACKAGE = Path(__file__).resolve().parent
TASKS = PACKAGE.parent / "tasks"
CALLER = PACKAGE / "tests" / "caller"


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


def small_cases():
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
    for label, data in [
        ("package", (PACKAGE.parent / "task-config" / "tasks.toml").read_bytes()),
        ("declaration order after each completion", diamond),
        ("reverse chain", chain(8)),
        ("wide", wide(8)),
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

    yield "invalid UTF-8", ready + b"# \xff", (1, b"", f"invalid UTF-8 at byte {len(ready) + 2}\n".encode())


def limits():
    full = "".join(f'[tasks.t{n}]\ntool = "true"\n' for n in range(256)).encode()
    ready = b'[tasks.ready]\ntool = "true"\n'
    yield "256 tasks", full, plan(full)
    yield "257 tasks", full + ready, (2, b"", b"manifest exceeds 256 tasks\n")
    excess = full + ready
    duplicate = f"duplicate task at byte {len(excess)}\n".encode()
    yield "duplicate beyond capacity", excess + ready, (1, b"", duplicate)
    yield "16385 bytes", ready.ljust(16385), (2, b"", b"cannot read manifest within 16384 bytes\n")


def run(command, data, cwd=PACKAGE):
    return subprocess.run(command, cwd=cwd, input=data, capture_output=True, timeout=60, check=False)


def check(label, result, expected):
    actual = result.returncode, result.stdout, result.stderr
    if actual != expected:
        raise AssertionError(f"{label} {result.args} expected {expected!r}, got {actual!r}")


def benchmark(binary, original):
    print("binary graph tasks median_ms min_ms max_ms samples_ms")
    for size in (8, 16, 32, 64, 128, 256):
        for graph in (chain, wide):
            data = graph(size)
            expected = plan(data)
            label = f"{graph.__name__} {size}"
            binaries = {"tasks": binary}
            if original is not None and graph is chain and size == 128:
                binaries["original"] = original
            samples = {name: [] for name in binaries}
            for exe in binaries.values():
                check(label, run([exe], data), expected)
            for _ in range(5):
                for name, exe in binaries.items():
                    start = perf_counter_ns()
                    result = run([exe], data)
                    samples[name].append((perf_counter_ns() - start) / 1e6)
                    check(label, result, expected)
            for name, times in samples.items():
                summary = [median(times), min(times), max(times)]
                print(name, label, *(f"{ms:.3f}" for ms in summary + times), flush=True)


def check_caller(compiler, binary):
    for command in ([binary], [compiler, "run", "--locked", "--"]):
        for label, data, (status, out, err) in small_cases():
            args = out.splitlines() if status == 0 else [err.split()[-1]]
            result = run([*command, *args], data, CALLER)
            check(label, result, (status, b"", b""))
        check("allocation refused", run(command, chain(64), CALLER), (3, b"", b""))
        check("output refused", run(command, chain(8), CALLER), (4, b"", b""))


def check_failures(compiler, work):
    source = subprocess.check_output([compiler, "dump-c", "--locked", "--bin", "tasks"], cwd=TASKS)
    host = (PACKAGE.parents[1] / "tests" / "native_host.c").read_bytes()
    binary = work / "faults"
    subprocess.run(
        ["cc", "-std=c11", "-UNDEBUG", "-x", "c", "-", "-o", binary],
        input=b"#define main run_program\n" + source + b"\n" + host, check=True,
    )
    # Read limit, failing allocation, failing read, failing write, requests, writes.
    data = chain(8)
    refused = run([binary, "16384", "2", "0", "0", "2", "0"], data)
    check("allocation refused", refused, (2, b"", b"out of memory\n"))
    partial = run([binary, "16384", "0", "0", "2", "-", "2"], data)
    check("second write refused", partial, (2, b"t7\n", b"cannot write task name\n"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("--bench", action="store_true", help="also time the native tasks command")
    parser.add_argument(
        "--original", type=Path, metavar="PATH",
        help="with --bench, compare the old tasks binary on the 128-task chain",
    )
    args = parser.parse_args()
    if args.original is not None and not args.bench:
        parser.error("--original requires --bench")
    compiler = args.compiler.resolve()
    with TemporaryDirectory(dir=PACKAGE) as work:
        tasks = Path(work) / "tasks"
        compare = Path(work) / "compare"
        for package, binary in [(TASKS, tasks), (CALLER, compare)]:
            subprocess.run(
                [compiler, "build", "--locked", "--bin", binary.name, "-o", binary],
                cwd=package, check=True,
            )
        for count, (label, data, expected) in enumerate([*small_cases(), *limits()], 1):
            check(label, run([tasks], data), expected)
        print(f"Native tasks passed {count} cases.", flush=True)
        check_failures(compiler, Path(work))
        print("Native tasks passed allocation and output failure checks.", flush=True)
        check_caller(compiler, compare)
        print("Native and interpreted callers agreed on order, offsets and refusals.", flush=True)
        if args.bench:
            benchmark(tasks, args.original.resolve() if args.original else None)


if __name__ == "__main__":
    main()
