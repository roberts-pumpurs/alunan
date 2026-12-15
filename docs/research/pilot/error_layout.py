"""Measure wrapping and recovering a scalar Result on arm64 macOS."""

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

typedef struct {
    uint32_t error;
#ifdef FIELDS
    uint16_t variant, cause;
#endif
    size_t value;
} Result;

__attribute__((noinline)) Result wrap(Result r) {
    if (!r.error) return r;
#ifdef FIELDS
    r.cause = r.error;
    r.variant = 321;
    r.error = 9;
#else
    r.error = (r.error << 24) | (321u << 8) | 9u;
#endif
    return r;
}

__attribute__((noinline)) Result unpack(Result r) {
#ifdef FIELDS
    if (r.error == 9 && r.variant == 321)
        return (Result){.error=r.cause, .value=r.value};
#else
    if ((r.error & 0x00ffffffu) == ((321u << 8) | 9u))
        return (Result){.error=r.error >> 24, .value=r.value};
#endif
    return r;
}

int main(void) {
    for (unsigned i = 0; i <= 255; ++i) {
        Result r = unpack(wrap((Result){.error=i, .value=SIZE_MAX-i}));
        assert(r.error == i && r.value == SIZE_MAX-i);
    }
    clock_t start = clock();
    size_t sum = 0;
    for (size_t n = 0; n < 8000000; ++n) {
        Result input = {.error=n % 4 == 0 ? 255 : 0, .value=n};
        Result out = unpack(wrap(input));
        sum += out.error + out.value;
    }
    printf("%zu %zu %.3f\n", sizeof(Result), sum, 1000.*(clock()-start)/CLOCKS_PER_SEC);
}
"""

with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "model.c"
    path.write_text(model)
    variants = {"packed": [], "fields": ["-DFIELDS"]}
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
            assert int(total) == 7999999 * 4000000 + 2000000 * 255
            timings[name].append(float(ms))
            if i == 9:
                print(name, width, "bytes per result,", sizes[name], "code bytes,",
                      round(statistics.median(timings[name]), 3), "ms")
