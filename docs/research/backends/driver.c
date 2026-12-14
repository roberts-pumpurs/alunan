#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <time.h>

extern uint32_t matches(const uint8_t *, size_t, const uint8_t *, size_t);

static void fill(uint8_t *bytes, size_t length, unsigned bits) {
    for (size_t i = 0; i < length; ++i)
        bytes[i] = (bits >> i) & 1 ? 0xff : 0;
}

static int verify(void) {
    uint8_t line[7], pattern[4];
    for (size_t n = 0; n <= sizeof line; ++n) {
        for (unsigned x = 0; x < (1u << n); ++x) {
            fill(line, n, x);
            for (size_t m = 0; m <= sizeof pattern; ++m) {
                for (unsigned y = 0; y < (1u << m); ++y) {
                    fill(pattern, m, y);
                    int found = 0;
                    for (size_t end = m; end <= n; ++end)
                        if (memcmp(line + end - m, pattern, m) == 0) found = 1;
                    if (matches(line, n, pattern, m) != (uint32_t)found) {
                        fprintf(stderr, "mismatch n=%zu x=%u m=%zu y=%u\n", n, x, m, y);
                        return 1;
                    }
                }
            }
        }
    }
    return 0;
}

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

int main(void) {
    if (verify()) return 1;
    static uint8_t line[1024 * 1024];
    const uint8_t pattern[] = "ark";
    for (int c = 0; c < 2; ++c) {
        memset(line, c ? 'a' : 'x', sizeof line);
        if (matches(line, sizeof line, pattern, 3)) return 2;
        double start = now();
        uint32_t hits = 0;
        for (int i = 0; i < 32; ++i)
            hits += matches(line, sizeof line, pattern, 3);
        double elapsed = now() - start;
        if (hits != 0) return 3;
        printf("%.2f\n", 32.0 / elapsed);
    }
    return 0;
}
