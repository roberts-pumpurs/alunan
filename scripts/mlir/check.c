#define _DARWIN_C_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

void alunan_xor4(uint8_t *dest, size_t length, const uint8_t *key);

enum { MAX_LENGTH = 16385 };

int main(void) {
    size_t page = getpagesize();
    size_t span = (MAX_LENGTH / page + 2) * page;
    size_t total = span + 2 * page;
    uint8_t *mapping = mmap(NULL, total, PROT_NONE, MAP_ANON | MAP_PRIVATE, -1, 0);
    uint8_t *expected = malloc(span);
    if (mapping == MAP_FAILED || !expected ||
        mprotect(mapping + page, span, PROT_READ | PROT_WRITE)) {
        perror("guard pages");
        return 1;
    }

    uint8_t *bytes = mapping + page;
    uint8_t header[6], input[MAX_LENGTH];
    for (size_t call = 0;; ++call) {
        size_t count = fread(header, 1, sizeof header, stdin);
        if (!count && feof(stdin)) break;
        if (count != sizeof header) return 2;
        size_t n = header[0] * 256u + header[1];
        if (n > MAX_LENGTH || fread(input, 1, n, stdin) != n) return 2;

        const struct { size_t dest, key; } layouts[] = {
            {0, span - 4}, {span - n, 0}, {17, span - 7},
        };
        for (size_t i = 0; i < sizeof layouts / sizeof layouts[0]; ++i) {
            size_t dest = layouts[i].dest, key = layouts[i].key;
            memset(bytes, 0xa5, span);
            memcpy(bytes + dest, input, n);
            memcpy(bytes + key, header + 2, 4);
            memcpy(expected, bytes, span);
            for (size_t j = 0; j < n; ++j) expected[dest + j] ^= header[2 + j % 4];

            alunan_xor4(bytes + dest, n, bytes + key);
            for (size_t at = 0; at < span; ++at) {
                if (bytes[at] == expected[at]) continue;
                fprintf(stderr, "call %zu length %zu layout %zu byte %td: %02x, expected %02x\n",
                        call, n, i, (bytes + at) - (bytes + dest), bytes[at], expected[at]);
                return 3;
            }
            if (i == 0 && fwrite(bytes + dest, 1, n, stdout) != n) return 4;
        }
    }
    free(expected);
    munmap(mapping, total);
    return fflush(stdout) == 0 ? 0 : 4;
}
