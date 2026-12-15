"""Compare two representations for errors with two leaf payloads on arm64 macOS."""

from pathlib import Path
import re
import statistics
import subprocess as sp
import tempfile

model = r"""
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <time.h>

typedef struct { uint32_t error; uint16_t variant, cause; size_t value; } Leaf;
#ifdef FLAT
typedef struct {
    uint32_t error;
    uint16_t variant;
    uint8_t first, second;
    size_t x, y;
} Pair;
#else
typedef struct { uint32_t error; uint16_t variant; Leaf x, y; } Pair;
#endif

__attribute__((noinline)) Pair wrap(Leaf a, Leaf b) {
#ifdef FLAT
    return (Pair){9, 3, a.error, b.error, a.value, b.value};
#else
    return (Pair){9, 3, a, b};
#endif
}

__attribute__((noinline)) Leaf unpack(Pair p, int right) {
    if (p.error != 9 || p.variant != 3) return (Leaf){0};
#ifdef FLAT
    return right ? (Leaf){.error=p.second, .value=p.y} : (Leaf){.error=p.first, .value=p.x};
#else
    return right ? p.y : p.x;
#endif
}

int main(void) {
    for (unsigned i = 0; i <= 255; ++i) {
        for (unsigned j = 0; j <= 255; ++j) {
            Leaf a = {.error=i,.value=SIZE_MAX-j}, b = {.error=j,.value=i};
            Pair pair = wrap(a, b);
            Leaf x = unpack(pair, 0), y = unpack(pair, 1);
            assert(x.error == a.error && y.error == b.error);
            assert(x.value == a.value && y.value == b.value);
        }
    }
    clock_t start = clock();
    size_t sum = 0;
    for (size_t n = 0; n < 4000000; ++n) {
        Pair p = wrap((Leaf){.error=8,.value=n}, (Leaf){.error=255,.value=2*n});
        Leaf x = unpack(p, 0), y = unpack(p, 1);
        sum += x.error + 2*y.error + x.value + 3*y.value;
    }
    printf("%zu %zu %.3f\n", sizeof(Pair), sum, 1000.*(clock()-start)/CLOCKS_PER_SEC);
}
"""

with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "model.c"
    path.write_text(model)
    variants = {"nested": [], "flat": ["-DFLAT"]}
    sizes = {}
    timings = {name: [] for name in variants}
    for name, flags in variants.items():
        binary = path.with_name(name)
        sp.run(["xcrun", "clang", "-O2", "-std=c11", *flags, path, "-o", binary], check=True)
        sections = sp.check_output(["xcrun", "size", "-m", binary], text=True)
        sizes[name] = re.search(r"Section __text: (\d+)", sections)[1]
    for i in range(10):
        for name in list(variants)[::(-1 if i % 2 else 1)]:
            width, total, ms = sp.check_output([path.with_name(name)], text=True).split()
            assert int(total) == 7 * 3999999 * 2000000 + 518 * 4000000
            timings[name].append(float(ms))
            if i == 9:
                print(name, width, "bytes per pair,", sizes[name], "code bytes,",
                      statistics.median(timings[name]), "ms median")
