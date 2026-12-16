// The host owns incomplete lines. A complete line in one read can
// point directly into the input until the reporter returns.
static int run_lines(Result (*report)(Bytes, Bytes), Bytes pattern) {
    uint8_t chunk[8192];
    Buffer pending = empty_buffer();
    int found = 0;
    Result result = {0};
    for (;;) {
        result = input.call(input.context, (Array){chunk, sizeof chunk});
        if (result.error) {
            release(&pending, &system_allocator);
            fprintf(stderr, "read failed: %s (os error %zu)\n", strerror((int)result.value), (size_t)result.value);
            return 2;
        }
        size_t count = result.value;
        if (!count) {
            if (pending.len) {
                result = report((Bytes){pending.data, pending.len}, pattern);
                if (!result.error && result.value) found = 1;
            }
            break;
        }
        size_t start = 0;
        while (start < count) {
            const uint8_t *end = memchr(chunk + start, '\n', count - start);
            Bytes part = {chunk + start, end ? (size_t)(end - (chunk + start)) : count - start};
            if (!end || pending.len) {
                result = append(&pending, part, &system_allocator);
                if (result.error || !end) break;
                part = (Bytes){pending.data, pending.len};
            }
            result = report(part, pattern);
            if (result.error) break;
            if (result.value) found = 1;
            pending.len = 0;
            start = (size_t)(end - chunk) + 1;
        }
        if (result.error) break;
    }
    release(&pending, &system_allocator);
    return result.error ? failed_result(result.error, result.value) : !found;
}
