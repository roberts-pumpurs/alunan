#include <stdio.h>

typedef struct { char write, close; const char *fail; int live; } Log;

static Result write_log(void *ctx, Bytes data) {
    Log *log = ctx;
    if (!log->live || data.len != 5 || memcmp(data.data, "event", 5)) abort();
    putchar(log->write);
    if (strchr(log->fail, log->write)) return (Result){.error=WRITE_ERROR, .value=ENOSPC};
    return (Result){0};
}

static int close_log(void *ctx) {
    Log *log = ctx;
    if (!log->live) abort();
    log->live = 0;
    putchar(log->close);
    return strchr(log->fail, log->close) != NULL;
}

static int lookup(void *ctx, Bytes path, OwnedFile *file) {
    Log *logs = ctx;
#ifdef TWO_DIRECTORIES
    const char *names[] = {"api/hits.log"};
#else
    const char *names[] = {"api/hits.log", "api/errors.log", "api/today.log"};
#endif
    for (size_t i = 0; i < sizeof names / sizeof *names; i++) {
        if (path.len != strlen(names[i]) || memcmp(path.data, names[i], path.len)) continue;
        Log *log = &logs[i % 2];
        if (log->live) abort();
        char id = '1' + (log->write - 'A');
        putchar(id);
        if (strchr(log->fail, id)) return 1;
        log->live = 1;
        *file = (OwnedFile){{log, write_log}, close_log};
        return 0;
    }
    abort();
}

int main(int argc, char **argv) {
    if (argc != 2) return 90;
    Log logs[] = {{'A', 'a', argv[1], 0}, {'B', 'b', argv[1], 0}};
    char *args[] = {argv[0], "event", NULL};
#ifdef TWO_DIRECTORIES
    int status = alunan_command(2, args, (Directory){logs, lookup}, (Directory){logs + 1, lookup});
#else
    int status = alunan_command(2, args, (Directory){logs, lookup});
#endif
    if (logs[0].live || logs[1].live) return 91;
    return status;
}
