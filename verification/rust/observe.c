#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

extern _Bool (*const increment)(uint8_t);
extern uint32_t BRIDGE_SYMBOL(const uint8_t *, size_t);

static uintptr_t slot;

void observe_slot(const uint8_t *base, size_t size) {
    slot = (uintptr_t)base;
    printf("slot %zu;", size);
}

uint32_t observe_call(const uint8_t *data, size_t len) {
    if (len != 2) abort();
    printf("enter %d %zu [%d,%d];", (uintptr_t)data == slot, len, data[0], data[1]);
    uint32_t result = BRIDGE_SYMBOL(data, len);
    printf("leave %d %zu [%d,%d] %u;", (uintptr_t)data == slot, len, data[0], data[1], result);
    return result;
}

int main(void) {
    for (unsigned a = 0; a <= UINT8_MAX; ++a) {
        printf("input %u;", a);
        printf("done %d\n", increment(a));
    }
}
