
// None has a null address. A successful empty range keeps its address.
static Bytes slice_text(Bytes text, size_t start, size_t end) {
    if (start > end || end > text.len ||
        (start < text.len && (text.data[start] & 0xC0) == 0x80) ||
        (end < text.len && (text.data[end] & 0xC0) == 0x80))
        return (Bytes){NULL, 0};
    return (Bytes){text.data + start, end - start};
}

static Bytes find_text(Bytes text, Bytes pattern) {
    if (pattern.len == 0) return (Bytes){text.data, 0};
    if (pattern.len <= text.len) {
        for (size_t i = 0; i <= text.len - pattern.len; ++i) {
            if (memcmp(text.data + i, pattern.data, pattern.len) == 0)
                return (Bytes){text.data + i, pattern.len};
        }
    }
    return (Bytes){NULL, 0};
}
