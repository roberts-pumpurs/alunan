typedef struct { uint8_t *base; size_t size, used; } Arena;

static uint8_t *arena_allocate(void *context, size_t size) {
    Arena *pool = context;
    if (size > pool->size - pool->used) return NULL;
    uint8_t *block = pool->base + pool->used;
    pool->used += size;
    return block;
}

// Released blocks become available together on reset.
static void arena_release(void *context, uint8_t *block) {}

static void arena_reset(Arena *pool) {
    pool->used = 0;
}
