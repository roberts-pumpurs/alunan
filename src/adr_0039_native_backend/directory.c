typedef struct { Writer writer; int (*close)(void *); } OwnedFile;
typedef struct { void *context; int (*open_append)(void *, Bytes, OwnedFile *); } Directory;
typedef struct {
    uint32_t error; uint16_t variant; uint8_t cause, next_cause;
    union { struct { size_t value, second; }; OwnedFile file; };
} OpenResult;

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
    const uint8_t *p = memchr(rule.data, '/', rule.len);
    const uint8_t *s = memchr(path.data, '/', path.len);
    if (!p || !s) return 0;
    size_t i = p - rule.data, j = s - path.data;
    return name_component((Bytes){rule.data, i}, (Bytes){path.data, j}) &&
           name_component((Bytes){p + 1, rule.len - i - 1}, (Bytes){s + 1, path.len - j - 1});
}

static OpenResult open_append(Directory dir, Bytes name, OpenResult denied) {
    OwnedFile file;
    if (!dir.open_append || dir.open_append(dir.context, name, &file)) return denied;
    return (OpenResult){.file=file};
}
