#include <fcntl.h>
#include <stdio.h>

// The host lends one name from a table of preopened append descriptors.
// Only the test runner supplies a filesystem path.
typedef struct { int source, fd, fail; } Log;

static Result write_log(void *ctx, Bytes data) {
    Log *log = ctx;
    putchar('w');
    int err = log->fail == 2 || log->fail == 4 ? ENOSPC
        : write_all(log->fd, data.data, data.len);
    return (Result){.error=err ? WRITE_ERROR : OK, .value=err};
}

static int close_log(void *ctx) {
    Log *log = ctx;
    putchar('c');
    if (log->fd < 0 || close(log->fd)) abort();
    log->fd = -1;
    return log->fail == 3 || log->fail == 4;
}

static int lookup(void *ctx, Bytes path, OwnedFile *file) {
    Log *log = ctx;
    putchar('o');
    const char key[] = "api/today.log";
    if (log->fail == 1 || path.len != sizeof(key) - 1 ||
        memcmp(path.data, key, path.len)) return 1;
    if (log->fd >= 0 || (log->fd = dup(log->source)) < 0) abort();
    *file = (OwnedFile){{ctx, write_log}, close_log};
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 3) return 90;
    // Direct abort uses _Exit. Record each operation before it returns.
    setvbuf(stdout, NULL, _IONBF, 0);
    Log log = {open(argv[1], O_WRONLY | O_APPEND), -1, atoi(argv[2])};
    if (log.source < 0) return 91;
    argv[2] = argv[0];
    int status = alunan_command(argc - 2, argv + 2, (Directory){&log, lookup});
    if (log.fd >= 0 || close(log.source)) return 92;
    return status;
}
