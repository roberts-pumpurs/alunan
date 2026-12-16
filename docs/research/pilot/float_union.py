"""Compare Float payloads in the arm64 Int | Float example of ADR 0017."""

from pathlib import Path
import re
import statistics
import subprocess as sp
import tempfile

source = r"""
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <time.h>

typedef struct {
    union { intptr_t integer; SCALAR real; };
    uint8_t tag;
} Number;

__attribute__((noinline)) Number make(double n) {
    return (Number){.real=n, .tag=1};
}
__attribute__((noinline)) double take(Number n) {
    if (n.tag == 1) return n.real;
    return n.integer;
}

static Number data[1 << 20];
int main(void) {
    unsigned exact = 0;
    for (unsigned i = 0; i < 8192; ++i) {
        double n = 16777216.0 + i;
        Number integer = {.integer=(intptr_t)n, .tag=0};
        assert(take(integer) == n);
        exact += take(make(n)) == n;
    }
    clock_t start = clock();
    double total = 0;
    for (unsigned pass = 0; pass < 4; ++pass) {
        for (size_t i = 0; i < (1 << 20); ++i) data[i] = make(i + 0.5);
        for (size_t i = 0; i < (1 << 20); ++i) total += take(data[i]);
    }
    assert(total == 2199023255552.0);
    printf("%zu %u %.3f\n", sizeof(Number), exact, 1000.*(clock()-start)/CLOCKS_PER_SEC);
}
"""

with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "model.c"
    path.write_text(source)
    times = {"float": [], "double": []}
    sizes = {}
    for kind in times:
        binary = path.with_name(kind)
        sp.run(["xcrun", "clang", "-O2", "-std=c11", f"-DSCALAR={kind}", path, "-o", binary], check=True)
        sections = sp.check_output(["xcrun", "size", "-m", binary], text=True)
        sizes[kind] = re.search(r"Section __text: (\d+)", sections)[1]
    for i in range(12):
        for kind in list(times)[::(-1 if i % 2 else 1)]:
            width, exact, ms = sp.check_output([path.with_name(kind)], text=True).split()
            times[kind].append(float(ms))
            if i == 11:
                print(kind, width, "bytes per element,", exact, "exact of 8192,",
                      sizes[kind], "code bytes,", statistics.median(times[kind]), "ms median")
