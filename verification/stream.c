#include "host_trace.h"

static int first, cancelled;
static size_t cursor;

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
