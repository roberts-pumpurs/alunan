#undef main
#include <assert.h>

static uint8_t *request(void *ctx, size_t size) {
    assert(size == 2);
    assert(write(2, "A", 1) == 1);
    return system_allocate(ctx, size);
}

static void release_block(void *ctx, uint8_t *data) {
    assert(write(2, "F", 1) == 1);
#ifdef TRACE_RELEASES
    assert(write(1, "-", 1) == 1);
    assert(write(1, data, 2) == 2);
    assert(write(1, "\n", 1) == 1);
#endif
    system_release(ctx, data);
}

static void on_exit(void) {
    assert(write(2, "E", 1) == 1);
}

int main(int argc, char **argv) {
    assert(atexit(on_exit) == 0);
    system_allocator.allocate = request;
    system_allocator.release = release_block;
    return run_program(argc, argv);
}
