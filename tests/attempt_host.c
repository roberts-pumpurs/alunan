#undef main
#include <assert.h>

static int requests, fail_at, releases;
static uint8_t *blocks[2];

static uint8_t *allocate(void *ctx, size_t size) {
    assert(requests < 2);
    int index = requests++;
    if (requests == fail_at) return NULL;
    return blocks[index] = system_allocate(ctx, size);
}

static void drop(void *ctx, uint8_t *block) {
    int expected = fail_at ? 0 : 1 - releases;
    assert(releases < 2 && block == blocks[expected]);
    ++releases;
    system_release(ctx, block);
}

static Result observe(void *ctx, Bytes bytes) {
    assert(releases == (fail_at ? 0 : 1));
    return write_line(ctx, bytes);
}

int main(int argc, char **argv) {
    assert(argc == 3);
    fail_at = atoi(argv[1]);
    system_allocator.allocate = allocate;
    system_allocator.release = drop;
    output.call = observe;
    int status = run_program(atoi(argv[2]), argv);
    assert(requests == (fail_at == 1 ? 1 : 2));
    assert(releases == requests - (fail_at != 0));
    return status;
}
