#undef main
#include <assert.h>
#include <stdio.h>
#include <string.h>

static int first, fail, requests;
static int cancelled, broken_pipe;
static size_t cursor;
static uint8_t *live[8];

static void bytes(const uint8_t *data, size_t n) {
    printf(" [");
    for (size_t i = 0; i < n; ++i) printf("%s%u", i ? ", " : "", data[i]);
    printf("]");
}

static Result chunk(void *context, Array dest) {
    const uint8_t data[] = "abc\na";
    printf(" read %zu", dest.len);
    if (cursor && cancelled) {
        printf(" Cancelled");
        return (Result){.error=READ_ERROR, .value=IO_CANCELLED};
    }
    size_t len = cancelled || broken_pipe ? 1 : sizeof(data) - 1;
    size_t n = cursor ? len - cursor : (size_t)first;
    assert(n <= dest.len);
    memcpy(dest.data, data + cursor, n);
    cursor += n;
    bytes(dest.data, n);
    return (Result){.value=n};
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

int main(int argc, char **argv) {
    assert(argc == 2);
    cancelled = !strcmp(argv[1], "cancelled");
    broken_pipe = !strcmp(argv[1], "brokenPipe");
    if (cancelled || broken_pipe) first = 1;
    else if (sscanf(argv[1], "refusal %d", &fail) == 1) first = 2;
    else if (sscanf(argv[1], "success %d", &first) != 1) return 1;
    assert(first >= 1 && first <= 5);
    input.call = chunk;
    output.call = line;
    system_allocator.allocate = allocate_block;
    system_allocator.release = free_block;
    printf("trace %s", argv[1]);
    Result r = f0((Bytes){(const uint8_t *)"a", 1}, &system_allocator);
    for (int i = 1; i <= requests; ++i) assert(!live[i]);
    if (r.error == OK && r.value == 1) puts(" Some(Ok(true))");
    else if (r.error == OUT_OF_MEMORY) puts(" Some(Err(OutOfMemory))");
    else if (r.error == READ_ERROR && r.value == IO_CANCELLED) puts(" Some(Err(ReadCancelled))");
    else if (r.error == WRITE_ERROR && r.value == IO_PIPE) puts(" Some(Err(Write(BrokenPipe)))");
    else assert(0);
}
