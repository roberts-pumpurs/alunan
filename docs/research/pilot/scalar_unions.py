"""Measure the storage and widening costs of Bool | u8 on arm64 macOS."""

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

typedef struct { size_t value; uint8_t tag; } Wide;
#ifdef SMALL
typedef struct { uint8_t value, tag; } Flag;
#else
typedef Wide Flag;
#endif

__attribute__((noinline)) Flag make(uint8_t x, unsigned boolean) {
    return (Flag){boolean ? x != 0 : x, boolean ? 2 : 3};
}

__attribute__((noinline)) Wide widen(Flag x) {
    return (Wide){x.value, x.tag};
}

static Flag data[1 << 20];
int main(void) {
    for (unsigned i = 0; i < 256; ++i) {
        for (unsigned kind = 0; kind < 2; ++kind) {
            Wide w = widen(make(i, kind));
            assert(w.tag == (kind ? 2 : 3));
            assert(w.value == (kind ? i != 0 : i));
        }
    }
    clock_t start = clock();
    size_t sum = 0;
    for (size_t pass = 0; pass < 4; ++pass) {
        for (size_t i = 0; i < (1 << 20); ++i) data[i] = make(i, (i >> 8) & 1);
        for (size_t i = 0; i < (1 << 20); ++i) {
            Wide w = widen(data[i]);
            sum += w.value + 256 * w.tag;
        }
    }
    printf("%zu %zu %.3f\n", sizeof(Flag), sum, 1000.*(clock()-start)/CLOCKS_PER_SEC);
}
"""

with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "model.c"
    path.write_text(source)
    variants = {"word": [], "byte": ["-DSMALL"]}
    times = {name: [] for name in variants}
    sizes = {}
    for name, flags in variants.items():
        binary = path.with_name(name)
        sp.run(["xcrun", "clang", "-O2", "-std=c11", *flags, path, "-o", binary], check=True)
        sections = sp.check_output(["xcrun", "size", "-m", binary], text=True)
        sizes[name] = re.search(r"Section __text: (\d+)", sections)[1]
    expected = (sum(range(256)) + 255 + 256 * 256 * (2 + 3)) * 8192
    for i in range(12):
        for name in list(variants)[::(-1 if i % 2 else 1)]:
            width, total, ms = sp.check_output([path.with_name(name)], text=True).split()
            assert int(total) == expected
            times[name].append(float(ms))
            if i == 11:
                print(name, width, "bytes per element,", sizes[name], "code bytes,",
                      statistics.median(times[name]), "ms median")
