static BufferResult concat_text(TextParts parts, Allocator *a) {
    size_t total = 0;
    for (size_t i = 0; i < parts.len; ++i) {
        if (parts.data[i].len > SIZE_MAX - total)
            return (BufferResult){.error = OUT_OF_MEMORY};
        total += parts.data[i].len;
    }
    if (!total) return (BufferResult){.error = OK, .buffer = empty_buffer()};
    uint8_t *data = a->allocate(a->context, total);
    if (!data) return (BufferResult){.error = OUT_OF_MEMORY};
    size_t offset = 0;
    for (size_t i = 0; i < parts.len; ++i) {
        Bytes part = parts.data[i];
        if (part.len) memcpy(data + offset, part.data, part.len);
        offset += part.len;
    }
    return (BufferResult){.error = OK, .buffer = {data, total, total}};
}
