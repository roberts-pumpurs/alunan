#undef main
#include <assert.h>
#include <string.h>

static int requests, releases, reads, writes, limit, fail_allocation, fail_read, fail_write;

static uint8_t *count_allocate(void *context, size_t n) {
    const char *size = getenv("ALUNAN_TEST_FIRST_SIZE");
    if (size && !requests) assert(n == (size_t)atoi(size));
    if (++requests == fail_allocation) return NULL;
    return system_allocate(context, n);
}

static void count_release(void *context, uint8_t *block) {
    const char *order = getenv("ALUNAN_TEST_RELEASE_PREFIXES");
    if (order) assert(order[releases] && *block == (uint8_t)order[releases]);
    ++releases;
    system_release(context, block);
}

static Result short_read(void *context, Array dest) {
    if (++reads == fail_read) return (Result){.error=READ_ERROR, .value=EIO};
    if (dest.len > (size_t)limit) dest.len = (size_t)limit;
    return read_input(context, dest);
}

static Result checked_write(void *context, Bytes bytes) {
    if (++writes == fail_write) return (Result){.error=WRITE_ERROR, .value=EPIPE};
    return write_line(context, bytes);
}

static Result checked_diagnostic(void *context, Bytes bytes) {
    assert(releases == requests - (fail_allocation && requests >= fail_allocation));
    return write_line(context, bytes);
}

int main(int argc, char **argv) {
    int pass_args = argc >= 8 && !strcmp(argv[7], "--");
    assert(pass_args || argc == 7 || argc == 8);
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
    assert(requests == atoi(argv[5]));
    assert(writes == atoi(argv[6]));
    assert(releases == requests - (fail_allocation && requests >= fail_allocation));
    const char *order = getenv("ALUNAN_TEST_RELEASE_PREFIXES");
    if (order) assert(strlen(order) == (size_t)releases);
    return status;
}
