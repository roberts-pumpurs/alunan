#undef main
#include <assert.h>
#include <stdio.h>

// Requests 1 and 4 share an address if both replacements succeed.
static struct {
    uint8_t bytes[4];
    int request;
    size_t size;
} slots[3];
static int requests;
static const char *outcomes;
static uint8_t *pending;

static uint8_t *allocate_slot(void *context, size_t size) {
    int id = ++requests;
    assert(id <= 4 && size <= sizeof slots[0].bytes && !pending);
    if (id > 2 && outcomes[id - 3] == '0') {
        fprintf(stderr, "fail %d %zu\n", id, size);
        return NULL;
    }
    int i = 0;
    while (i < 3 && slots[i].request) ++i;
    assert(i < 3);
    slots[i].request = id;
    slots[i].size = size;
    if (id > 2) pending = slots[i].bytes;
    fprintf(stderr, "alloc %d %zu %d\n", id, size, i);
    return slots[i].bytes;
}

static void release_slot(void *context, uint8_t *block) {
    int i = 0;
    while (i < 3 && slots[i].bytes != block) ++i;
    assert(i < 3 && slots[i].request);
    if (pending) {
        // Each old block is full when the next append asks for space.
        assert(pending != block && !memcmp(pending, block, slots[i].size));
        pending = NULL;
    }
    fprintf(stderr, "free %d %d\n", slots[i].request, i);
    slots[i].request = 0;
    memset(block, 0, sizeof slots[i].bytes);
}

int main(int argc, char **argv) {
    assert(argc == 2);
    outcomes = argv[1];
    system_allocator.allocate = allocate_slot;
    system_allocator.release = release_slot;
    return run_program(1, argv);
}
