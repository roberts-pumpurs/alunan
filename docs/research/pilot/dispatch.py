"""Compare two matcher implementations with known and forwarded callees."""
from pathlib import Path
import statistics
import subprocess
import tempfile

source = r"""
#include <stdint.h>
#include <stdio.h>
#include <time.h>

typedef struct { const unsigned char *data; size_t len; } Bytes;
typedef int (*Matcher)(unsigned char, Bytes);

static int first(unsigned char needle, Bytes line) {
    return line.len && line.data[0] == needle;
}

static int last(unsigned char needle, Bytes line) {
    return line.len && line.data[line.len - 1] == needle;
}

#ifndef BOUNDARY
#define BOUNDARY
#endif

#define SCAN(name, test, extra) \
static BOUNDARY size_t name(unsigned char needle, const unsigned char *input extra) { \
    size_t hits = 0; \
    for (size_t i = 0; i < 65536; i++) { \
        Bytes line = {input + i * 32, 32}; \
        hits += test(needle, line); \
    } \
    return hits; \
}

#ifdef DIRECT
SCAN(scan_first, first, )
SCAN(scan_last, last, )
#else
#define ARG , Matcher test
SCAN(scan, test, ARG)
#endif

static unsigned char input[65536 * 32];
int main(void) {
    uint32_t x = 1;
    for (size_t i = 0; i < sizeof input; i++) {
        x = x * 1664525u + 1013904223u;
        input[i] = x >> 24;
    }
    clock_t start = clock();
    size_t count = 0;
    for (unsigned i = 0; i < 128; i++) {
#ifdef DIRECT
        count += scan_first(i, input) + scan_last(i, input);
#else
        count += scan(i, input, first) + scan(i, input, last);
#endif
    }
    printf("%zu %.3f\n", count, (clock() - start) * 1000.0 / CLOCKS_PER_SEC);
}
"""

def read(*cmd):
    return subprocess.check_output(cmd, text=True).strip()

def reference():
    x = 1
    count = 0
    for i in range(65536 * 32):
        x = (x * 1664525 + 1013904223) % 2**32
        if i % 32 in (0, 31) and x >> 24 < 128:
            count += 1
    return count

with tempfile.TemporaryDirectory() as d:
    expected = reference()
    file = Path(d) / 'dispatch.c'
    file.write_text(source)
    print(read('xcrun', 'clang', '--version').splitlines()[0])
    for boundary in (False, True):
        executables = {}
        for mode in ('direct', 'pointer'):
            exe = Path(d) / mode
            flags = ['-DDIRECT'] if mode == 'direct' else []
            if boundary:
                flags.append('-DBOUNDARY=__attribute__((noinline))')
            subprocess.run(['xcrun','clang','-O2','-Wall','-Werror',*flags,file,'-o',exe],check=True)
            assembly = read('xcrun', 'otool', '-tv', exe)
            code = int(next(line.split()[2] for line in read('xcrun','size','-m',exe).splitlines()
                       if 'Section __text:' in line))
            print('boundary',boundary,mode,code,'text bytes',assembly.count('\tblr\t'),'indirect call sites')
            executables[mode] = exe
        samples = {mode: [] for mode in executables}
        for i in range(7):
            for mode in list(executables)[::1 if i % 2 == 0 else -1]:
                hits, ms = read(executables[mode]).split()
                assert int(hits) == expected
                samples[mode].append(float(ms))
        for mode, times in samples.items():
            print(mode,expected,'hits',statistics.median(times),'median CPU ms',times)
