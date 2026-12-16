"""Measure standalone checks while varying the number of imported source files."""

import os
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def generate(root, count):
    # Every rule imports the same helper. Each rule has a distinct caller.
    (root / "common.alu").write_text(
        "pub fn same(a: usize, b: usize) -> Bool { a == b }\n"
    )
    lines = []
    calls = []
    for i in range(count):
        name = f"rule{i}.alu"
        lines.append(f'import "{name}";')
        (root / name).write_text(
            'import "common.alu";\n'
            f"pub fn rule{i}(n: usize) -> Bool {{ same(n, {i}) }}\n"
        )
        calls.append(f"    if rule{i}(argv.len()) {{ return 0; }}")
    lines += ["fn main(argv: &[Bytes]) -> Int {", *calls, "    1", "}"]
    # Also exercise a command without imports.
    if not count:
        lines[-2] = "    0"
    main = root / "main.alu"
    main.write_text("\n".join(lines))
    return main


def measure(compilers):
    for count in (0, 8, 64, 256):
        with tempfile.TemporaryDirectory() as home:
            source = generate(Path(home), count)
            env = dict(os.environ, HOME=home)
            times = {exe: [] for exe in compilers}
            for exe in compilers:
                subprocess.run([exe, "run", source], env=env, check=True)
            for i in range(9):
                for exe in compilers[::(-1 if i % 2 else 1)]:
                    start = time.perf_counter_ns()
                    subprocess.run([exe, "check", source], env=env, check=True)
                    times[exe].append((time.perf_counter_ns() - start) / 1e6)
            for exe, samples in times.items():
                print(count, exe, "median ms", round(statistics.median(samples), 3))


if __name__ == "__main__":
    measure(sys.argv[1:] or ["target/release/alunan"])
