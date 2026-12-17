#define _POSIX_C_SOURCE 200809L
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

void alunan_xor4(uint8_t *dest, size_t length, const uint8_t *key);

static uint64_t now(clockid_t clock) {
    struct timespec ts;
    if (clock_gettime(clock, &ts) != 0) {
        perror("clock_gettime");
        exit(1);
    }
    return ts.tv_sec * UINT64_C(1000000000) + ts.tv_nsec;
}

int main(int argc, char **argv) {
    size_t length = argc == 2 ? strtoul(argv[1], NULL, 10) : 0;
    if (length == 0 || length > 16385) {
        return 2;
    }

    _Alignas(16) uint8_t bytes[1 + 16385];
    _Alignas(16) const uint8_t mask[] = {0, 0x37, 0xfa, 0x21, 0x3d};
    uint8_t *dest = bytes + 1;
    const uint8_t *key = mask + 1;
    for (size_t i = 0; i < length; ++i) {
        dest[i] = (uint8_t)i;
    }
    for (size_t i = 0; i < 256; ++i) {
        alunan_xor4(dest, length, key);
    }

    size_t passes = ((256 * 1024 * 1024 + length - 1) / length) | 1;
    uint64_t wall = now(CLOCK_MONOTONIC);
    uint64_t cpu = now(CLOCK_PROCESS_CPUTIME_ID);
    for (size_t i = 0; i < passes; ++i) {
        alunan_xor4(dest, length, key);
    }
    cpu = now(CLOCK_PROCESS_CPUTIME_ID) - cpu;
    wall = now(CLOCK_MONOTONIC) - wall;

    for (size_t i = 0; i < length; ++i) {
        if (dest[i] != ((uint8_t)i ^ key[i % 4])) {
            fprintf(stderr, "mask mismatch at byte %zu of %zu\n", i, length);
            return 1;
        }
    }
    printf("%zu %" PRIu64 " %" PRIu64 "\n", passes, wall, cpu);
    return 0;
}
