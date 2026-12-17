// The buffer counts records. The allocator and memcpy count bytes.
static Result append_record(Buffer *b, const void *item, size_t stride, Allocator *a) {
    if (b->len == b->capacity) {
        if (b->capacity > SIZE_MAX / 2) return (Result){.error=OUT_OF_MEMORY};
        size_t capacity = b->capacity ? b->capacity * 2 : 1;
        size_t size;
        if (__builtin_mul_overflow(capacity, stride, &size)) return (Result){.error=OUT_OF_MEMORY};
        uint8_t *next = a->allocate(a->context, size);
        if (!next) return (Result){.error=OUT_OF_MEMORY};
        if (b->capacity) {
            memcpy(next, b->data, b->len * stride);
            a->release(a->context, b->data);
        }
        b->data = next;
        b->capacity = capacity;
    }
    memcpy(b->data + b->len * stride, item, stride);
    b->len++;
    return (Result){.error=OK};
}
