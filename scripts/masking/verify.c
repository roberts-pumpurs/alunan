#define _DEFAULT_SOURCE
#define _DARWIN_C_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

void alunan_xor4(uint8_t *dest, size_t length, const uint8_t *key);

enum { MaxPayload = 16385, Padding = 16, MaxBuffer = MaxPayload + 2 * Padding };

static uint8_t *guarded_end(size_t size) {
    long page = sysconf(_SC_PAGESIZE);
    if (page <= 0) return NULL;
    size_t bytes = (size + page - 1) / page * page;
    uint8_t *base = mmap(NULL, bytes + page, PROT_READ | PROT_WRITE,
                         MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (base == MAP_FAILED || mprotect(base + bytes, page, PROT_NONE)) return NULL;
    return base + bytes;
}

int main(void) {
    uint8_t *end = guarded_end(MaxPayload);
    uint8_t *key_end = guarded_end(4);
    if (!end || !key_end) {
        perror("guard page");
        return 1;
    }
    uint8_t header[4];
    if (fread(header, 1, 2, stdin) != 2) return 1;
    size_t count = header[0] * 256 + header[1];
    for (size_t i = 0; i < count; ++i) {
        if (fread(header, 1, 4, stdin) != 4) return 1;
        size_t start = header[1], n = header[2] * 256 + header[3];
        if (header[0] != 4 || start > Padding || n > MaxPayload) return 2;
        size_t size = start + n + Padding;
        _Alignas(16) uint8_t buf[MaxBuffer], storage[Padding + 4];
        uint8_t *key = storage + 1 + n % Padding;
        uint8_t expected_key[4], expected[MaxBuffer];
        if (fread(key, 1, 4, stdin) != 4 || fread(buf, 1, size, stdin) != size ||
            fread(expected_key, 1, 4, stdin) != 4 ||
            fread(expected, 1, size, stdin) != size) return 1;

        memcpy(end - n, buf + start, n);
        memcpy(key_end - 4, key, 4);
        alunan_xor4(buf + start, n, key);
        if (memcmp(key, expected_key, 4) || memcmp(buf, expected, size)) {
            fprintf(stderr, "call %zu, length %zu, key or buffer mismatch\n", i, n);
            return 3;
        }
        alunan_xor4(end - n, n, key_end - 4);
        if (memcmp(key_end - 4, expected_key, 4) || memcmp(end - n, expected + start, n)) {
            fprintf(stderr, "call %zu, length %zu, guarded mismatch\n", i, n);
            return 4;
        }
    }
    return 0;
}
