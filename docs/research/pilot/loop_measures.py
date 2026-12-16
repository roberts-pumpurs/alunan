"""Check two-counter loops against a finite reference and time cold checks."""

import itertools
import os
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path
from statistics import median
from time import perf_counter_ns

TEMPLATE = Path(__file__).resolve().parents[3] / "tests/programs/loop-progress-sum.alu"


def program(x, y, z, w):
    return (TEMPLATE.read_text()
            .replace("left -= 2", f"left -= {x}")
            .replace("right += 1", f"right += {y}")
            .replace("right -= 2", f"right -= {z}")
            .replace("left += 1", f"left += {w}"))


def cycles(x, y, z, w):
    # The box is closed. Above it, the left arm reduces left or exits,
    # and the right arm reduces right and leaves left at most four.
    for left, right in itertools.product(range(13), repeat=2):
        seen = set()
        while left > 1 or right > 1:
            if (left, right) in seen:
                return True
            seen.add((left, right))
            if left >= 2:
                if right >= 10:
                    break
                left, right = left - x, right + y
            else:
                left, right = left + w, right - z
            assert 0 <= left <= 12 and 0 <= right <= 12
    return False


def main(compilers):
    counts = Counter()
    timings = {compiler: [] for compiler in compilers}
    with tempfile.TemporaryDirectory() as work:
        source = Path(work) / "loop.alu"
        for x, y, z, w in itertools.product([1, 2], range(4), [1, 2], range(4)):
            source.write_text(program(x, y, z, w))
            repeats = cycles(x, y, z, w)
            counts["cycle" if repeats else "finite"] += 1
            if x * z > y * w:
                assert not repeats
                counts["positive weights"] += 1
            for compiler in compilers:
                with tempfile.TemporaryDirectory(dir=work) as home:
                    start = perf_counter_ns()
                    result = subprocess.run([compiler, "check", source], capture_output=True,
                                            env=dict(os.environ, HOME=home), timeout=10)
                    timings[compiler].append((perf_counter_ns() - start) / 1e6)
                if result.returncode == 0:
                    assert not repeats, source.read_text()
                    counts[compiler] += 1
                elif result.returncode != 2 or not result.stderr.startswith(
                        b"error: cannot prove loop progress on every back edge"):
                    raise RuntimeError((source.read_text(), result))
    print(dict(counts))
    for compiler, times in timings.items():
        print(f"{compiler} {len(times)} programs, median {median(times):.2f} ms")


if __name__ == "__main__":
    main(sys.argv[1:])
