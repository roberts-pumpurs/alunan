static int name_component(Bytes rule, Bytes name) {
    if (!name.len || name.data[0] == '.' || memchr(name.data, 0, name.len) ||
        memchr(name.data, '/', name.len)) return 0;
    for (size_t i = 0; i < rule.len; i++) {
        if (rule.data[i] == '*') {
            if (name.len < rule.len) return 0;
            size_t suffix = rule.len - i - 1;
            return !memchr(rule.data + i + 1, '*', suffix) &&
                   !memcmp(rule.data + i + 1, name.data + (name.len - suffix), suffix);
        }
        if (i >= name.len || rule.data[i] != name.data[i]) return 0;
    }
    return name.len == rule.len;
}

static int path_matches(Bytes rule, Bytes path) {
    if (!rule.len || !path.len) return 0;
    if (rule.len == 2 && !memcmp(rule.data, "**", 2)) {
        if (memchr(path.data, 0, path.len)) return 0;
        size_t start = 0;
        for (size_t i = 0; i <= path.len; i++) {
            if (i != path.len && path.data[i] != '/') continue;
            if (i == start || (i - start == 1 && path.data[start] == '.') ||
                (i - start == 2 && !memcmp(path.data + start, "..", 2))) return 0;
            start = i + 1;
        }
        return 1;
    }
    const uint8_t *p = memchr(rule.data, '/', rule.len);
    const uint8_t *s = memchr(path.data, '/', path.len);
    if (!p) return name_component(rule, path);
    if (!s) return 0;
    size_t i = p - rule.data, j = s - path.data;
    return name_component((Bytes){rule.data, i}, (Bytes){path.data, j}) &&
           name_component((Bytes){p + 1, rule.len - i - 1}, (Bytes){s + 1, path.len - j - 1});
}
