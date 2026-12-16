#include <fcntl.h>

typedef struct { int fd, calls, fail; } Log;

static Result append_bytes(void *context, Bytes bytes) {
    Log *log = context;
    int error = ++log->calls == log->fail ? ENOSPC
        : write_all(log->fd, bytes.data, bytes.len);
    return (Result){.error=error ? WRITE_ERROR : OK, .value=error};
}

int main(int argc, char **argv) {
    if (argc != 4) return 90;
    Log log = {open(argv[1], O_WRONLY | O_APPEND), 0, atoi(argv[2])};
    if (log.fd < 0) return 91;
    // The host keeps the path, failure setting and descriptor.
    char *args[] = {argv[0], argv[3], NULL};
    int status = alunan_command(2, args, (Writer){&log, append_bytes});
    if (log.calls != (log.fail == 1 ? 1 : 2)) return 92;
    if (write(log.fd, "!", 1) != 1 || close(log.fd)) return 93;
    return status;
}
