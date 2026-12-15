"""Measure standalone commands with a fresh cache for every sequence."""

import os
import re
import subprocess as sp
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
from time import perf_counter_ns

ROOT = Path(__file__).resolve().parents[3]
COMPILER = ROOT / "target/release/alunan"
SOURCE = (ROOT / "examples/grep.alu").read_text()


def sequence(directory, action):
    env = dict(os.environ, HOME=str(directory))
    path = directory / "program.alu"
    command = [COMPILER, action, path]
    if action == "build":
        command.extend(["-o", directory / "grep"])
    times = []
    for source in [SOURCE, SOURCE, SOURCE.replace("start <=", "start == 0 && start <=")]:
        path.write_text(source)
        start = perf_counter_ns()
        sp.run(command, env=env, check=True)
        times.append((perf_counter_ns() - start) / 1e6)
    return times


for action in ["check", "build"]:
    samples = []
    for _ in range(7):
        with TemporaryDirectory() as work:
            samples.append(sequence(Path(work), action))
    print(action, "median ms (empty, repeated, prefix)", *(round(median(t), 2) for t in zip(*samples)))

with TemporaryDirectory() as work:
    for label in ["empty", "repeated"]:
        stats = sp.run(
            ["/usr/bin/time", "-l", COMPILER, "check", ROOT / "examples/grep.alu"],
            env=dict(os.environ, HOME=work),
            capture_output=True, text=True, check=True,
        )
        print(label, "peak checker bytes", re.search(r"(\d+)\s+maximum resident", stats.stderr)[1])
