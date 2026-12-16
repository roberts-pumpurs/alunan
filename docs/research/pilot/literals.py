"""Measure validation work per caller with a warm arithmetic cache."""

import os
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile
from time import perf_counter_ns

source = Path("tests/programs/literal-repeat.alu").read_text()
compilers = sys.argv[1:]
if not compilers:
    raise SystemExit("usage: python3 docs/research/pilot/literals.py COMPILER ...")

with tempfile.TemporaryDirectory() as home:
    path = Path(home) / "repeat.alu"
    for size, distinct in [(3, False), (96, False), (128, False), (128, True)]:
        second = "b" if distinct else "a"
        path.write_text(source.replace(r'a\x62c', second * size).replace('abc', 'a' * size))
        times = {compiler: [] for compiler in compilers}
        for iteration in range(22):
            for compiler in compilers[::(-1) ** iteration]:
                env = dict(os.environ, HOME=str(Path(home) / str(compilers.index(compiler))))
                command = [compiler, "check", path]
                if not iteration:
                    command.append("--trace")
                start = perf_counter_ns()
                result = subprocess.run(command, env=env, capture_output=True)
                elapsed = (perf_counter_ns() - start) / 1e6
                if result.returncode != 0:
                    assert result.returncode == 2 and b"evaluation budget exhausted" in result.stderr, result
                if iteration:
                    times[compiler].append(elapsed)
                else:
                    print(size, "distinct" if distinct else "equal", compiler, "status", result.returncode,
                          "valid calls", result.stderr.count(b"evaluate predicate valid"))
        for compiler in compilers:
            print(compiler, f"{median(times[compiler]):.3f} ms")
