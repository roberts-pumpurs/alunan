#undef main
#include <assert.h>
#include <string.h>

// A digit in release_order names the one-based allocation request.
// The order stays observable even if the program clears a buffer.
static const char *release_order;
static uint8_t *blocks[10];
static int requests, releases, reads, writes, limit, fail_allocation, fail_read, fail_write;

static uint8_t *count_allocate(void *context, size_t n) {
    const char *size = getenv("ALUNAN_TEST_FIRST_SIZE");
    if (size && !requests) assert(n == (size_t)atoi(size));
    if (++requests == fail_allocation) return NULL;
    uint8_t *block = system_allocate(context, n);
    if (release_order) {
        assert(requests < 10);
        blocks[requests] = block;
    }
    return block;
}

static void count_release(void *context, uint8_t *block) {
    if (release_order) {
        int request = release_order[releases] - '0';
        assert(request > 0 && request <= requests && block == blocks[request]);
        blocks[request] = NULL;
    }
    ++releases;
    system_release(context, block);
}

static Result short_read(void *context, Array dest) {
    if (++reads == fail_read) return (Result){.error=READ_ERROR, .value=EIO};
    const char *split = getenv("ALUNAN_TEST_SPLIT");
    if (split && reads == 1) {
        size_t first = (size_t)atoi(split);
        assert(first && first <= dest.len);
        dest.len = first;
        Result r = read_input(context, dest);
        assert(r.error == OK && r.value == first);
        return r;
    }
    if (dest.len > (size_t)limit) dest.len = (size_t)limit;
    return read_input(context, dest);
}

static Result checked_write(void *context, Bytes bytes) {
    if (++writes == fail_write) {
        const char *reason = getenv("ALUNAN_TEST_WRITE_ERROR");
        int code = EPIPE;
        if (reason && !strcmp(reason, "full")) code = ENOSPC;
        if (reason && !strcmp(reason, "denied")) code = EACCES;
        return (Result){.error=WRITE_ERROR, .value=code};
    }
    return write_line(context, bytes);
}

static Result checked_diagnostic(void *context, Bytes bytes) {
    assert(releases == requests - (fail_allocation && requests >= fail_allocation));
    return write_line(context, bytes);
}

int main(int argc, char **argv) {
    int pass_args = argc >= 8 && !strcmp(argv[7], "--");
    assert(pass_args || argc == 7 || argc == 8);
    release_order = getenv("ALUNAN_TEST_RELEASE_ORDER");
    limit = atoi(argv[1]);
    fail_allocation = atoi(argv[2]);
    fail_read = atoi(argv[3]);
    fail_write = atoi(argv[4]);
    system_allocator.allocate = count_allocate;
    system_allocator.release = count_release;
    input.call = short_read;
    output.call = checked_write;
    diagnostics.call = checked_diagnostic;
    char *args[] = {argv[0], "ark", NULL};
    int status = pass_args ? run_program(argc - 7, argv + 7)
                           : run_program(argc == 8 ? 1 : 2, args);
    if (strcmp(argv[5], "-")) assert(requests == atoi(argv[5]));
    assert(writes == atoi(argv[6]));
    assert(releases == requests - (fail_allocation && requests >= fail_allocation));
    if (release_order) assert(strlen(release_order) == (size_t)releases);
    return status;
}
