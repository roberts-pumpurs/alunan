"""Measure two independent error causes and their scalar union tags."""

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

#ifdef WIDE
#define HEADER uint16_t variant, cause_variant, next_variant; \
    uint8_t error, cause, next_cause, member, next_member
#else
#define HEADER uint16_t variant; uint8_t error, cause, next_cause, \
    cause_variant, next_variant, member:4, next_member:4
#endif
typedef struct { HEADER; size_t value; } Result;
typedef struct { HEADER; size_t value, second; } Pair;

__attribute__((noinline)) Pair both(Result a, Result b) {
    return (Pair){.error=12, .variant=3,
        .cause=a.error, .cause_variant=a.variant, .member=a.cause, .value=a.value,
        .next_cause=b.error, .next_variant=b.variant, .next_member=b.cause, .second=b.value};
}

__attribute__((noinline)) Result first(Pair pair) {
    return (Result){.error=pair.cause, .variant=pair.cause_variant,
        .cause=pair.member, .value=pair.value};
}

__attribute__((noinline)) Result second(Pair pair) {
    return (Result){.error=pair.next_cause, .variant=pair.next_variant,
        .cause=pair.next_member, .value=pair.second};
}

static Result sample(size_t n) {
    return (Result){.error=n%255+1, .variant=n%256, .cause=(n>>8)%8, .value=SIZE_MAX-n};
}

int main(void) {
    size_t sum = 0;
    clock_t start = clock();
    for (size_t n = 0; n < 2000000; ++n) {
        Result a = sample(n), b = sample(1999999-n);
        Pair pair = both(a, b);
        Result x = first(pair), y = second(pair);
        assert(pair.error == 12 && pair.variant == 3);
        assert(x.error == a.error && y.error == b.error);
        assert(x.variant == a.variant && y.variant == b.variant);
        assert(x.cause == a.cause && y.cause == b.cause);
        assert(x.value == a.value && y.value == b.value);
        sum += x.error + y.cause + x.variant + y.value;
    }
    printf("%zu %zu %zu %.3f\n", sizeof(Result), sizeof(Pair), sum,
        1000.*(clock()-start)/CLOCKS_PER_SEC);
}
"""

with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "model.c"
    path.write_text(model)
    variants = {"compact": [], "wide": ["-DWIDE"]}
    sizes = {}
    timings = {name: [] for name in variants}
    results = set()
    for name, flags in variants.items():
        binary = path.with_name(name)
        sp.run(["xcrun", "clang", "-O2", "-std=c11", *flags, path, "-o", binary], check=True)
        sections = sp.check_output(["xcrun", "size", "-m", binary], text=True)
        sizes[name] = re.search(r"Section __text: (\d+)", sections)[1]
    for i in range(10):
        for name in list(variants)[::(-1 if i % 2 else 1)]:
            single, pair, total, ms = sp.check_output([path.with_name(name)], text=True).split()
            results.add(total)
            timings[name].append(float(ms))
            if i == 9:
                print(name, single, pair, "bytes,", sizes[name], "code bytes,",
                      round(statistics.median(timings[name]), 3), "ms")
    assert len(results) == 1
