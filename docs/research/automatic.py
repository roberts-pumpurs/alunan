"""Run from any directory with Flux on PATH. Pass --bench to time fresh processes."""

import argparse
import subprocess
import tempfile
from pathlib import Path
from statistics import median
from time import perf_counter

SOURCE = Path(__file__).with_suffix(".rs").read_text()
FLUX = ["flux", "--crate-type=lib", "-Fcheck-overflow=strict", "-Fno-panic"]


def edit(source, old, new):
    if source.count(old) != 1:
        raise ValueError(f"Expected one occurrence of {old!r}")
    return source.replace(old, new)


def cases():
    bounds = "possible out-of-bounds access"
    yield "original", SOURCE, None
    yield "skip last", edit(SOURCE, "while start <=", "while start <"), None
    yield "overrun", edit(SOURCE, "while i < pattern", "while i <= pattern"), bounds
    yield "bad guard", edit(SOURCE, "if i < bytes", "if i <= bytes"), "precondition"
    yield "unknown read count", edit(SOURCE, "{n <= size}", ""), bounds
    yield "no library contracts", edit(SOURCE, "extern crate flux_core;", ""), bounds

    counters = edit(SOURCE, "        let j = 2 * i;\n", "")
    counters = edit(
        counters, "    while i < input", "    let mut j = 0;\n    while i < input"
    )
    counters = edit(counters, "input[i] % 16;", "input[i] % 16;\n        j += 2;")
    yield "two counters", counters, bounds

    yield (
        "positive addition",
        """
#[flux::spec(fn(x: i32{x > 0}, y: i32{y > 0}) -> i32{v: v > 0})]
pub fn add(x: i32, y: i32) -> i32 { x + y }
""",
        "may overflow",
    )


def check(directory):
    for name, source, error in cases():
        (directory / "trial.rs").write_text(source)
        result = subprocess.run(
            [*FLUX, "trial.rs"],
            check=False,
            cwd=directory,
            capture_output=True,
            text=True,
            timeout=30,
        )
        output = result.stdout + result.stderr
        if error is None:
            ok = result.returncode == 0
        else:
            ok = result.returncode != 0 and error in output
        if not ok:
            raise RuntimeError(f"{name}: unexpected result\n{output}")
        print(f"{name}: {error or 'accepted'}")


def benchmark(directory, count):
    original = SOURCE[SOURCE.index("pub fn matches") :]
    source = "extern crate flux_core;\n" + original
    for i in range(1, count):
        copy = original.replace("fn matches(", f"fn matches_{i}(")
        source += copy.replace(
            "if pattern.len() >", f"if pattern.len() < {i} || pattern.len() >"
        )
    changed = source.replace("while i < pattern", "while i != pattern", 1)
    times = {"rustc": [], "fresh": [], "unchanged": [], "one edit": []}
    rust = source.removeprefix("extern crate flux_core;\n")
    for run in range(10):
        cache = f"-Fcache=cache-{count}-{run}"
        commands = {
            "rustc": (rust, ["rustc", "--crate-type=lib", "--emit=metadata"]),
            "fresh": (source, [*FLUX, cache]),
            "unchanged": (source, [*FLUX, cache]),
            "one edit": (changed, [*FLUX, cache]),
        }
        for case, (code, command) in commands.items():
            (directory / "matcher.rs").write_text(code)
            start = perf_counter()
            subprocess.run(
                [*command, "matcher.rs"],
                cwd=directory,
                check=True,
                capture_output=True,
                timeout=60,
            )
            if run:
                times[case].append(1000 * (perf_counter() - start))
    for case, samples in times.items():
        print(
            f"{count:2} {case:10} median {median(samples):.1f} ms "
            f"range {min(samples):.1f}..{max(samples):.1f}"
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bench", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        check(Path(work))
        if args.bench:
            for size in (1, 16):
                benchmark(Path(work), size)
