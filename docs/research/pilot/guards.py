"""Time standalone checks and count solver calls for loan conflicts."""

import os
import subprocess
import sys
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
from time import perf_counter_ns

ROOT = Path(__file__).resolve().parents[3]
COMPILER = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT / "target/release/alunan"


def sequence(path, source, edited):
    for text in [source, source, edited]:
        path.write_text(text)
        start = perf_counter_ns()
        run = subprocess.run(
            [COMPILER, "check", path, "--trace"],
            env=dict(os.environ, HOME=str(path.parent)),
            capture_output=True, text=True, check=True,
        )
        elapsed = (perf_counter_ns() - start) / 1e6
        yield elapsed, run.stderr.count("borrow proof ")


for name, original, edit in [
    ("tests/programs/guarded-snapshot.alu", "mid <= index", "index >= mid"),
    ("tests/programs/adjacent-write.alu", "b'X'", "b'Q'"),
    ("examples/grep.alu", "start <=", "start == 0 && start <="),
    ("tests/programs/guarded-view.alu", "mid <= lower && lower <= index", "mid <= index"),
]:
    source = (ROOT / name).read_text()
    edited = source.replace(original, edit)
    assert edited != source
    samples = []
    for _ in range(7):
        with TemporaryDirectory() as work:
            samples.append(list(sequence(Path(work) / "input.alu", source, edited)))
    for stage, measurements in zip(["empty", "warm", "edit"], zip(*samples)):
        times, counts = zip(*measurements)
        print(name, stage, round(median(times), 2), "ms", sorted(set(counts)), "loan queries")
