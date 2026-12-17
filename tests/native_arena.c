#include <assert.h>

static int local_requests, local_frees, local_resets;
static struct { Arena *pool; uint8_t *block; } live[sizeof sizes / sizeof *sizes];

static uint8_t *count_arena_allocate(void *context, size_t size) {
    int i = local_requests++;
    assert(i < sizeof sizes / sizeof *sizes && size == sizes[i]);
    const char *target = getenv("ALUNAN_TEST_GROW");
    if (target && i == 2) {
        assert(live[0].block && live[i - 1].block && live[0].pool != live[i - 1].pool);
        assert(context == live[atoi(target)].pool);
    }
    uint8_t *block = arena_allocate(context, size);
    if (block) {
        if (target) memset(block, 0, size);
        live[i].pool = context;
        live[i].block = block;
    }
    return block;
}

static void count_arena_release(void *context, uint8_t *block) {
    int i = 0;
    while (i < local_requests && live[i].block != block) ++i;
    assert(block && i < local_requests && live[i].pool == context);
    const char *order = getenv("ALUNAN_TEST_ARENA_ORDER");
    if (order) assert(order[local_frees] == '1' + i);
    const char *target = getenv("ALUNAN_TEST_GROW");
    if (target) {
        // Arena release alone leaves the old bytes readable until reset.
        assert(local_requests == 3);
        uint8_t *replacement = live[local_requests - 1].block;
        if (!local_frees && replacement) {
            assert(i == atoi(target) && *replacement == *block);
        }
        memset(block, 0, sizes[i]);
    }
    live[i].block = NULL;
    ++local_frees;
    arena_release(context, block);
}

static void count_arena_reset(Arena *pool) {
    for (int i = 0; i < local_requests; ++i)
        assert(!live[i].block || live[i].pool != pool);
    ++local_resets;
    arena_reset(pool);
}

static void check_arena(int releases, int resets) {
    assert(local_requests == sizeof sizes / sizeof *sizes);
    for (int i = 0; i < local_requests; ++i) assert(!live[i].block);
    assert(local_frees == releases && local_resets == resets);
}

#define arena_allocate count_arena_allocate
#define arena_release count_arena_release
#define arena_reset count_arena_reset
