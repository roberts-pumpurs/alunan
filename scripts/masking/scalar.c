#include <stddef.h>
#include <stdint.h>

void alunan_xor4(uint8_t *dest, size_t length, const uint8_t *key) {
    for (size_t i = 0; i < length; ++i) {
        dest[i] ^= key[i % 4];
    }
}
