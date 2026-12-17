#include <stddef.h>
#include <stdint.h>

void alunan_xor4(uint8_t *dest, size_t length, const uint8_t *key) {
    const uint8_t a = key[0], b = key[1], c = key[2], d = key[3];
    size_t end = length - length % 4;
    for (size_t i = 0; i < end; i += 4) {
        dest[i] ^= a;
        dest[i + 1] ^= b;
        dest[i + 2] ^= c;
        dest[i + 3] ^= d;
    }
    for (size_t j = 0; j < length % 4; ++j) {
        dest[end + j] ^= key[j];
    }
}
