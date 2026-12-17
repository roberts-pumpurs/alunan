#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int log_fd = -1;
static off_t value_bytes;

static int fault(const char *point) {
    return !strcmp(getenv("STORE_FAULT"), point);
}

static void event(char code) {
    if (write(STDERR_FILENO, &code, 1) != 1)
        _exit(90);
}

static int fail_io(void) {
    event('F');
    errno = EIO;
    return -1;
}

static int opened(int fd) {
    if (fd < 0 || log_fd != -1)
        _exit(91);
    event('O');
    return log_fd = fd;
}

static ssize_t query_read(int fd, void *data, size_t size) {
    static int scanned;
    if (fd == STDIN_FILENO) {
        if (fault("short") && size > 1)
            size = 1;
        ssize_t n = read(fd, data, size);
        return n == 0 && fault("input") ? fail_io() : n;
    }
    if (fd != log_fd)
        _exit(92);
    if (fault("scan") && scanned)
        return fail_io();
    if ((fault("short") || fault("scan")) && size > 37)
        size = 37;
    ssize_t n = read(fd, data, size);
    if (n > 0) {
        scanned = 1;
        event('R');
    } else if (n == 0) {
        event('E');
        if (fault("rename")) {
            if (rename("managed/next.log", "managed/store.log"))
                _exit(93);
            event('N');
        }
    }
    return n;
}

static ssize_t query_pread(int fd, void *data, size_t size, off_t offset) {
    if (fd != log_fd)
        _exit(94);
    if (fault("rename") && offset != atoll(getenv("STORE_OFFSET")) + value_bytes)
        _exit(95);
    if (value_bytes && fault("value"))
        return fail_io();
    if (value_bytes && fault("value-eof")) {
        event('F');
        return 0;
    }
    if ((fault("short") || fault("value") || fault("value-eof")) && size > 31)
        size = 31;
    ssize_t n = pread(fd, data, size, offset);
    if (n > 0) {
        value_bytes += n;
        event('P');
    }
    return n;
}

static int query_close(int fd) {
    if (fd == log_fd && fault("rename") && value_bytes != atoll(getenv("STORE_LENGTH")))
        _exit(96);
    if (close(fd))
        _exit(97);
    event(fd == log_fd ? 'C' : 'D');
    return fault(fd == log_fd ? "file-close" : "dir-close") ? fail_io() : 0;
}

static ssize_t query_write(int fd, const void *data, size_t size) {
    if (fd == STDOUT_FILENO && fault("output"))
        return fail_io();
    return write(fd, data, size);
}

#ifdef __linux__
// The managed reader uses SYS_openat2 on Linux.
#define syscall(...) opened(syscall(__VA_ARGS__))
#else
#define openat(...) opened(openat(__VA_ARGS__))
#endif
#define read query_read
#define pread query_pread
#define write query_write
#define close query_close
