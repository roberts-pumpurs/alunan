typedef struct { union { Writer writer; Reader reader; }; int (*close)(void *); } OwnedFile;
typedef struct { void *context; int (*open_append)(void *, Bytes, OwnedFile *); } Directory;
typedef struct {
    RESULT_HEADER;
    union { struct { size_t value, second; }; OwnedFile file; };
} OpenResult;
typedef struct {
    RESULT_HEADER;
    union { size_t value; OwnedFile file; };
    size_t second;
} WideOpenResult;

static OpenResult open_append(Directory dir, Bytes name, OpenResult denied) {
    OwnedFile file;
    if (!dir.open_append || dir.open_append(dir.context, name, &file)) return denied;
    return (OpenResult){.file=file};
}
