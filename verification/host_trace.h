#undef main
#include <assert.h>
#include <stdio.h>
#include <string.h>

static int fail, requests;
static int broken_pipe;
static uint8_t *live[8];

static void bytes(const uint8_t *data, size_t n) {
    printf(" [");
    for (size_t i = 0; i < n; ++i) printf("%s%u", i ? ", " : "", data[i]);
    printf("]");
}

static Result line(void *context, Bytes data) {
    printf(" write");
    bytes(data.data, data.len);
    if (broken_pipe) {
        printf(" BrokenPipe");
        return (Result){.error=WRITE_ERROR, .value=IO_PIPE};
    }
    return (Result){0};
}

static uint8_t *allocate_block(void *context, size_t n) {
    printf(" alloc %zu", n);
    if (++requests == fail) {
        printf(" failed");
        return NULL;
    }
    assert(requests < 8);
    return live[requests] = system_allocate(context, n);
}

static void free_block(void *context, uint8_t *block) {
    int id = 1;
    while (id <= requests && live[id] != block) ++id;
    assert(block && id <= requests);
    printf(" free %d", id);
    bytes(block, released_len);
    live[id] = NULL;
    system_release(context, block);
}
