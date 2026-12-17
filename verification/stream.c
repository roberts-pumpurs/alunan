#undef main
#include <assert.h>
#include <stdio.h>
#include <string.h>

static int first, fail, requests;
static size_t cursor;
static uint8_t *live[8];

static void bytes(const uint8_t *data, size_t n) {
    printf(" [");
    for (size_t i = 0; i < n; ++i) printf("%s%u", i ? ", " : "", data[i]);
    printf("]");
}

static Result chunk(void *context, Array dest) {
    const uint8_t data[] = "abc\na";
    size_t n = cursor ? sizeof(data) - 1 - cursor : (size_t)first;
    assert(n <= dest.len);
    memcpy(dest.data, data + cursor, n);
    cursor += n;
    printf(" read %zu", dest.len);
    bytes(dest.data, n);
    return (Result){.value=n};
}

static Result line(void *context, Bytes data) {
    printf(" write");
    bytes(data.data, data.len);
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

int main(int argc, char **argv) {
    assert(argc == 3);
    first = atoi(argv[1]);
    fail = atoi(argv[2]);
    input.call = chunk;
    output.call = line;
    system_allocator.allocate = allocate_block;
    system_allocator.release = free_block;
    printf("trace %d %d", first, fail);
    Result r = f0((Bytes){(const uint8_t *)"a", 1}, &system_allocator);
    for (int i = 1; i <= requests; ++i) assert(!live[i]);
    assert((r.error == OK && r.value == 1) || r.error == OUT_OF_MEMORY);
    puts(r.error == OK ? " Some(Ok(true))" : " Some(Err(OutOfMemory))");
}
