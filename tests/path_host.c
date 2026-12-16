typedef struct { char id, fail; int live; const char *path; } Log;

static int close_log(void *ctx) {
    Log *log = ctx;
    if (!log->live) abort();
    log->live = 0;
    char id = log->id + ('a' - 'A');
    putchar(id);
    return id == log->fail;
}

static int lookup(void *ctx, Bytes path, OwnedFile *file) {
    Log *log = ctx;
    if (log->live || path.len != strlen(log->path) || memcmp(path.data, log->path, path.len)) abort();
    putchar(log->id);
    if (log->id == log->fail) return 1;
    log->live = 1;
    *file = (OwnedFile){{ctx, NULL}, close_log};
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 3) return 90;
    Log logs[] = {{'A', *argv[2], 0, argv[1]}, {'B', *argv[2], 0, argv[1]}};
    int status = alunan_command(2, argv, (Directory){logs, lookup}, (Directory){logs + 1, lookup});
    if (logs[0].live || logs[1].live) return 91;
    return status;
}
