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
    if (!dir.open_append) return denied;
    int status = dir.open_append(dir.context, name, &file);
    if (!status) return (OpenResult){.file=file};
#ifdef OpenError_Denied
    denied.value = status - 1;
#endif
    return denied;
}

static Result close_file(OwnedFile file, Result failed) {
    int status = file.close(file.writer.context);
    if (!status) return (Result){0};
#ifdef CloseError_Failed
    failed.value = status - 1;
#endif
    return failed;
}
