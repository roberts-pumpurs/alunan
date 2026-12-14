"""Compare four routes to an arm64 macOS object. See ../native-backends.md."""

import os
import re
from pathlib import Path
from statistics import median
from subprocess import PIPE, run
from tempfile import TemporaryDirectory
from time import perf_counter_ns

HERE = Path(__file__).resolve().parent
NIGHTLY = "nightly-2026-11-25"


def output(*args):
    return run(args, cwd=HERE, check=True, stdout=PIPE, text=True).stdout.strip()


def commands():
    os.environ["SDKROOT"] = output("xcrun", "--sdk", "macosx", "--show-sdk-path")
    clang = output("xcrun", "--find", "clang")
    rustc = output("rustup", "which", "--toolchain", NIGHTLY, "rustc")
    print(output(clang, "--version").splitlines()[0])
    print(output(rustc, "-Vv"))
    rust = [
        rustc,
        "--edition=2024",
        "--crate-type=lib",
        "--emit=obj",
        "-Cpanic=abort",
        "-Copt-level=2",
        "matcher.rs",
    ]
    backend = os.environ.get("CLIF_BACKEND", "cranelift")
    return clang, {
        "C / Clang": [clang, "-std=c11", "-c", "-O2", "matcher.c"],
        "LLVM IR / Clang": [clang, "-c", "-O2", "matcher.ll"],
        "Rust / LLVM": rust,
        "Rust / Cranelift": [*rust, f"-Zcodegen-backend={backend}"],
    }


def compare(work):
    clang, routes = commands()
    driver = work / "driver.o"
    output(clang, "-O2", "-c", "driver.c", "-o", driver)
    obj, exe = work / "matcher.o", work / "probe"
    samples = {name: [] for name in routes}
    names = list(routes)
    for i in range(13):
        for name in names:
            start = perf_counter_ns()
            build = run(
                [*routes[name], "-o", obj],
                check=False,
                cwd=HERE,
                stderr=PIPE,
                text=True,
            )
            compiled = perf_counter_ns()
            if build.stderr and (i == 0 or build.returncode):
                print(build.stderr)
            build.check_returncode()
            output(clang, obj, driver, "-o", exe)
            linked = perf_counter_ns()
            output("strip", exe)
            rates = [float(v) for v in output(exe).splitlines()]
            assert len(rates) == 2
            if i == 0:
                print(name, "undefined symbols:", output("nm", "-u", obj) or "none")
                print(output("otool", "-L", exe))
                report = work / "report"
                output(
                    clang,
                    "-std=c11",
                    "-O2",
                    "-DTEST_REPORT",
                    "report.c",
                    obj,
                    "-o",
                    report,
                )
                output(report)
            if i >= 2:
                code = re.search(
                    r"\(__TEXT, __text\): (\d+)", output("size", "-m", obj)
                )
                samples[name].append(
                    (
                        (compiled - start) / 1e6,
                        (linked - compiled) / 1e6,
                        (linked - start) / 1e6,
                        *rates,
                        int(code[1]),
                        exe.stat().st_size,
                    )
                )
        names.append(names.pop(0))
    print("route: compile ms, link ms, total ms, x MiB/s, a MiB/s, code B, stripped B")
    for name, rows in samples.items():
        print(name, [round(median(values), 2) for values in zip(*rows)])


if __name__ == "__main__":
    with TemporaryDirectory() as work:
        compare(Path(work))
