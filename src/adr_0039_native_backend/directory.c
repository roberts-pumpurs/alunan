typedef struct { Writer writer; int (*close)(void *); } OwnedFile;
typedef struct { void *context; int (*open_append)(void *, Bytes, OwnedFile *); } Directory;
typedef struct {
    uint32_t error; uint16_t variant; uint8_t cause, next_cause;
    union { struct { size_t value, second; }; OwnedFile file; };
} OpenResult;

static OpenResult open_append(Directory dir, Bytes name, OpenResult denied) {
    OwnedFile file;
    if (!dir.open_append || dir.open_append(dir.context, name, &file)) return denied;
    return (OpenResult){.file=file};
}
