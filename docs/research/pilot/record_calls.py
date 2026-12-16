"""Measure non-inlined shared receiver calls on the arm64 macOS target."""

from pathlib import Path
import re
import statistics
import subprocess as sp
import tempfile

model = r"""
#include <stdint.h>
#include <stdio.h>
#include <time.h>

typedef struct { const uint8_t *data; size_t len; } Bytes;
typedef struct { Bytes first, second; size_t start; } Window;

__attribute__((noinline))
#if defined(FIELDS)
uint8_t read_at(const Bytes *second, const size_t *start) {
    return *start < second->len ? second->data[*start] : '?';
}
#define READ(w) read_at(&(w).second, &(w).start)
#elif defined(POINTER)
uint8_t read_at(const Window *w) {
    return w->start < w->second.len ? w->second.data[w->start] : '?';
}
#define READ(w) read_at(&(w))
#else
uint8_t read_at(Window w) {
    return w.start < w.second.len ? w.second.data[w.start] : '?';
}
#define READ(w) read_at(w)
#endif

int main(void) {
    uint8_t bytes[256];
    for (size_t i = 0; i < 256; ++i) bytes[i] = i;
    Window row = {{bytes + 64, 32}, {bytes, 192}, 0};
    clock_t start = clock();
    size_t sum = 0;
    for (size_t i = 0; i < 8000000; ++i) {
        row.start = i % 256;
        sum += READ(row);
    }
    printf("%zu %zu %.3f\n", sizeof(Window), sum, 1000.*(clock()-start)/CLOCKS_PER_SEC);
}
"""

with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "model.c"
    path.write_text(model)
    variants = {"value": [], "pointer": ["-DPOINTER"], "fields": ["-DFIELDS"]}
    sizes = {}
    timings = {name: [] for name in variants}
    for name, flags in variants.items():
        binary = path.with_name(name)
        sp.run(["xcrun", "clang", "-O2", "-std=c11", *flags, path, "-o", binary], check=True)
        sections = sp.check_output(["xcrun", "size", "-m", binary], text=True)
        sizes[name] = re.search(r"Section __text: (\d+)", sections)[1]
    order = list(variants)
    for i in range(12):
        for name in order:
            width, total, ms = sp.check_output([path.with_name(name)], text=True).split()
            assert int(total) == (sum(range(192)) + 64 * ord("?")) * (8000000 // 256)
            timings[name].append(float(ms))
        order = order[1:] + order[:1]
    for name in variants:
        print(name, width, "bytes per record,", sizes[name], "code bytes,",
              statistics.median(timings[name]), "ms median")
