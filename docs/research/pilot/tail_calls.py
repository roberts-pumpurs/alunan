"""Measure equal-signature tail transfers at two optimization levels."""

import os
import statistics
import subprocess as sp
import tempfile
import time
from pathlib import Path

SOURCE = r"""
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static size_t odd(size_t n, size_t x);
__attribute__((noinline)) static size_t even(size_t n, size_t x) {
    if (!n) return x;
    TAIL return odd(n - 1, x * 17 + 3);
}
__attribute__((noinline)) static size_t odd(size_t n, size_t x) {
    if (!n) return x;
    TAIL return even(n - 1, x * 13 + 7);
}

int main(int argc, char **argv) {
    size_t n = strtoul(argv[1], NULL, 10);
    clock_t start = clock();
    size_t result = even(n, 1);
    printf("%zu %.0f\n", result, 1e6 * (clock() - start) / CLOCKS_PER_SEC);
}
"""

LOOP = """
static size_t even(size_t n, size_t x) {
    for (;;) {
        if (!n) return x;
        x = x * 17 + 3;
        n--;
        if (!n) return x;
        x = x * 13 + 7;
        n--;
    }
}
"""


def main():
    variants = {
        "ordinary": SOURCE.replace("TAIL", ""),
        "musttail": SOURCE.replace("TAIL", "__attribute__((musttail))"),
        "loop": SOURCE[:SOURCE.index("static size_t odd")] + LOOP + SOURCE[SOURCE.index("int main"):],
    }
    n = 1_000_000
    expected = 1
    for i in range(n):
        expected = (expected * (13 if i % 2 else 17) + (7 if i % 2 else 3)) % (1 << 64)
    with tempfile.TemporaryDirectory() as tmp:
        os.chdir(tmp)
        for opt in ("-O0", "-O2"):
            times = {key: [] for key in variants}
            for key, code in variants.items():
                start = time.monotonic()
                sp.run(["xcrun", "clang", "-Werror", "-std=c11", opt, "-xc", "-", "-o", key],
                       check=True, input=code.encode())
                ms = round(1000 * (time.monotonic() - start))
                print(opt, key, ms, "ms build", Path(key).stat().st_size, "bytes")
            keys = list(variants)
            for i in range(12):
                for key in keys[i % 3:] + keys[:i % 3]:
                    if times[key] is None:
                        continue
                    run = sp.run(["sh", "-c", 'ulimit -c 0 && ulimit -s 1024 && exec "$@"',
                                  "sh", "./" + key, str(n)], capture_output=True, timeout=5)
                    if run.returncode < 0 and key == "ordinary":
                        print(opt, key, "signal", -run.returncode)
                        times[key] = None
                        continue
                    run.check_returncode()
                    value, us = map(int, run.stdout.split())
                    assert value == expected, (key, value, expected)
                    times[key].append(us)
            for key, samples in times.items():
                if samples:
                    print(opt, key, statistics.median(samples), "median us")


if __name__ == "__main__":
    main()
