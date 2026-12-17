#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int root_fd = -1;
static int fault(const char *point) {
    return !strcmp(getenv("STORE_FAULT"), point);
}

// Let the driver reopen the log before it kills the publisher.
static void checkpoint(const char *point) {
    if (fault(point)) {
        if (write(STDERR_FILENO, "K", 1) != 1)
            _exit(90);
        for (;;)
            pause();
    }
}

static int fail_io(void) {
    errno = EIO;
    return -1;
}

static ssize_t input_read(int fd, void *data, size_t size) {
    ssize_t n = read(fd, data, size);
    if (fd == STDIN_FILENO && !n && fault("input"))
        return fail_io();
    return n;
}

static int reserve(int root, const char *path, int flags, mode_t mode) {
    // All cases start with a free sibling. A second attempt is a retry.
    if (root_fd != -1)
        _exit(91);
    root_fd = root;
    return openat(root, path, flags, mode);
}

static ssize_t transfer(int fd, const void *data, size_t size) {
    static size_t sent;
    if (fd <= STDERR_FILENO)
        return write(fd, data, size);
    // Stop after the frame header.
    if (fault("write") || fault("kill-write")) {
        if (sent == 7)
            return fail_io();
        if (size > 7 - sent)
            size = 7 - sent;
    }
    ssize_t n = write(fd, data, size);
    if (n > 0) {
        sent += n;
        if (sent == 7)
            checkpoint("kill-write");
    }
    return n;
}

static int sync_stage(int fd) {
    if (fault(fd == root_fd ? "dir-sync" : "file-sync"))
        return fail_io();
    int result = fsync(fd);
    if (!result)
        checkpoint(fd == root_fd ? "kill-dir-sync" : "kill-file-sync");
    return result;
}

static int install(int root, const char *temp, int other, const char *dest) {
    static int attempted;
    if (attempted++)
        _exit(92);
    if (fault("refuse")) {
        errno = EXDEV;
        return -1;
    }
    if (fault("unknown-before"))
        return fail_io();
    int result = renameat(root, temp, other, dest);
    if (result)
        return result;
    checkpoint("kill-rename");
    if (fault("unknown-after")) {
        int fd = openat(root, temp, O_CREAT | O_EXCL | O_WRONLY, 0600);
        if (fd < 0 || write(fd, "other", 5) != 5 || close(fd))
            _exit(93);
        return fail_io();
    }
    return 0;
}

static int release_fd(int fd) {
    int result = close(fd);
    if (!result && fault(fd == root_fd ? "dir-close" : "file-close"))
        return fail_io();
    return result;
}

#define read input_read
#define openat reserve
#define write transfer
#define fsync sync_stage
#define renameat install
#define close release_fd
