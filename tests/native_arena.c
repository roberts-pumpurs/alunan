#include <assert.h>

static int local_requests, local_frees, local_resets, live_blocks;

static uint8_t *count_arena_allocate(void *context, size_t size) {
    assert(local_requests < sizeof sizes / sizeof *sizes);
    assert(size == sizes[local_requests++]);
    uint8_t *block = arena_allocate(context, size);
    if (block) ++live_blocks;
    return block;
}

static void count_arena_release(void *context, uint8_t *block) {
    assert(live_blocks > 0);
    --live_blocks;
    ++local_frees;
    arena_release(context, block);
}

static void count_arena_reset(Arena *pool) {
    assert(!live_blocks);
    ++local_resets;
    arena_reset(pool);
}

#define arena_allocate count_arena_allocate
#define arena_release count_arena_release
#define arena_reset count_arena_reset
