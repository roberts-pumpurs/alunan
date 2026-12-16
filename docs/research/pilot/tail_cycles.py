"""Enumerate three-function call graphs and compare against simple cycle enumeration."""

import argparse
import itertools
import os
import subprocess
import tempfile
from pathlib import Path
from statistics import median
from time import perf_counter_ns

NAMES = ("first", "second", "third")
EDGES = tuple(itertools.permutations(NAMES, 2))
PARAMS = "n: usize, a: Bool, b: Bool, c: Bool"


def program(edges):
    # A separate input bit per function makes every simple cycle selectable.
    for name, flag in zip(NAMES, "abc"):
        yield f"fn {name}({PARAMS}) -> Bool {{"
        yield "    if n == 0 { return true; }"
        calls = [
            f"{dst}({value}, a, b, c)"
            for (src, dst), value in edges.items() if src == name and value
        ]
        if len(calls) == 2:
            yield f"    if {flag} {{ return {calls[0]}; }}"
        yield "    " + (calls[-1] if calls else "false")
        yield "}"


def verdict(edges):
    strict = True
    for length in (2, 3):
        for path in itertools.permutations(NAMES, length):
            values = [edges[edge] for edge in zip(path, path[1:] + path[:1])]
            if all(values) and "n" in values:
                strict = False
                if all(value == "n" for value in values):
                    return "stalled"
    return "strict" if strict else "forwarding"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("compiler")
    parser.add_argument("--strict", action="store_true", help="expect a decrease at each recursive call")
    parser.add_argument("--computed", action="store_true", help="pass equal counters as n - 0")
    parser.add_argument("--reuse", action="store_true", help="compare every edit with a fresh check")
    args = parser.parse_args()
    warm = []
    times = {key: [] for key in ["strict", "forwarding", "stalled"]}
    with tempfile.TemporaryDirectory() as work:
        source = Path(work) / "cycles.alu"
        for index, labels in enumerate(itertools.product(("", "n", "n - 1"), repeat=len(EDGES))):
            edges = dict(zip(EDGES, labels))
            actual = {edge: "n - 0" if args.computed and value == "n" else value
                      for edge, value in edges.items()}
            source.write_text("\n".join(program(actual)) + "\n")
            expected = verdict(edges)
            reject = expected == "stalled" or (args.strict and expected == "forwarding")
            with tempfile.TemporaryDirectory(dir=work) as home:
                start = perf_counter_ns()
                result = subprocess.run([args.compiler, "check", source],
                                        env=dict(os.environ, HOME=home), capture_output=True)
                times[expected].append((perf_counter_ns() - start) / 1e6)
            if args.reuse:
                start = perf_counter_ns()
                edited = subprocess.run(result.args, env=dict(os.environ, HOME=work), capture_output=True)
                warm.append((perf_counter_ns() - start) / 1e6)
                if (edited.returncode, edited.stdout, edited.stderr) != (
                    result.returncode, result.stdout, result.stderr
                ):
                    raise RuntimeError((index, source.read_text(), result, edited))
            if (result.returncode != (2 if reject else 0) or result.stdout
                    or (reject and b"cannot prove recursive calls decrease" not in result.stderr)):
                raise RuntimeError((index, expected, source.read_text(), result))
    if warm:
        cold = sum(times.values(), [])
        print(f"{len(warm)} checks agree, median fresh {median(cold):.2f} ms, edits {median(warm):.2f} ms")
    for group, samples in times.items():
        print(f"{group} {len(samples)} programs, median {median(samples):.2f} ms")


if __name__ == "__main__":
    main()
