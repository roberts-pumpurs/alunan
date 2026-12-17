#include <stdint.h>
#include <stdio.h>

void alunan_xor4(uint8_t *dest, size_t length, const uint8_t *key);

int main(void) {
    uint8_t data[17] = {0};
    const uint8_t key[] = {0x37, 0xfa, 0x21, 0x3d};
    alunan_xor4(data, sizeof data, key);
    return fwrite(data, 1, sizeof data, stdout) != sizeof data;
}
