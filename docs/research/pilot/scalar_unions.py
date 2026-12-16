"""Measure the storage and widening costs of Bool | u8 with and without u32 on arm64 macOS."""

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
typedef struct { PAYLOAD value; uint8_t tag; } Flag;

__attribute__((noinline)) Flag make(uint32_t x, unsigned kind) {
#ifdef COUNTS
    if (kind == 2) return (Flag){x, 4};
#endif
    return (Flag){kind ? x != 0 : (uint8_t)x, kind ? 2 : 3};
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
#ifdef COUNTS
    uint32_t edges[] = {0, 1, 255, 256, INT32_MAX, INT32_MAX + 1u, UINT32_MAX};
    for (unsigned i = 0; i < sizeof(edges)/sizeof(edges[0]); ++i) {
        Wide w = widen(make(edges[i], 2));
        assert(w.tag == 4 && w.value == edges[i]);
    }
#endif
    clock_t start = clock();
    size_t sum = 0;
    for (size_t pass = 0; pass < 4; ++pass) {
        for (size_t i = 0; i < (1 << 20); ++i) {
#ifdef COUNTS
            data[i] = make(UINT32_MAX - i, i % 3);
#else
            data[i] = make((uint8_t)i, (i >> 8) & 1);
#endif
        }
        for (size_t i = 0; i < (1 << 20); ++i) {
            Wide w = widen(data[i]);
            sum += w.value + 256 * w.tag;
        }
    }
    printf("%zu %zu %.3f\n", sizeof(Flag), sum, 1000.*(clock()-start)/CLOCKS_PER_SEC);
}
"""

def compare(tmp, small, flags, expected):
    path = Path(tmp) / "model.c"
    path.write_text(source)
    times = {"size_t": [], small: []}
    sizes = {}
    for name in times:
        binary = path.with_name(name)
        sp.run(["xcrun", "clang", "-O2", "-std=c11", *flags, f"-DPAYLOAD={name}", path, "-o", binary], check=True)
        sections = sp.check_output(["xcrun", "size", "-m", binary], text=True)
        sizes[name] = re.search(r"Section __text: (\d+)", sections)[1]
    for i in range(12):
        for name in list(times)[::(-1 if i % 2 else 1)]:
            width, total, ms = sp.check_output([path.with_name(name)], text=True).split()
            assert int(total) == expected
            times[name].append(float(ms))
            if i == 11:
                print(name, width, "bytes per element,", sizes[name], "code bytes,",
                      statistics.median(times[name]), "ms median")

with tempfile.TemporaryDirectory() as tmp:
    compare(tmp, "uint8_t", [], (sum(range(256)) + 255 + 256 * 256 * (2 + 3)) * 8192)
    total = sum(((n % 256) + 768, 1 + 512, n + 1024)[i % 3]
                for i, n in enumerate(range(2**32 - 1, 2**32 - 1 - 2**20, -1)))
    compare(tmp, "uint32_t", ["-DCOUNTS"], 4 * total)
