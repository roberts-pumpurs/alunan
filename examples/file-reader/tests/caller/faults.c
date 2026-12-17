#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

static int sample_fd = -1;
static int live;

static ssize_t short_read(int fd, void *dest, size_t count) {
    if (fd == sample_fd && getenv("FAIL_READ")) {
        fputs("read-error\n", stderr);
        errno = EIO;
        return -1;
    }
    ssize_t n = read(fd, dest, count > 1024 ? 1024 : count);
    if (fd != sample_fd || n <= 0)
        fprintf(stderr, "read %zd\n", n);
    sample_fd = fd;
    return n;
}

static void *allocate_block(size_t size) {
    if (live && getenv("FAIL_GROWTH")) {
        fputs("out-of-memory\n", stderr);
        return NULL;
    }
    void *block = malloc(size);
    if (block)
        ++live;
    return block;
}

static void release_block(void *block) {
    if (block && --live == 0)
        fputs("released\n", stderr);
    free(block);
}

static int checked_close(int fd) {
    if (close(fd))
        abort();
    if (fd != sample_fd) {
        fputs("directory-closed\n", stderr);
        return 0;
    }
    fprintf(stderr, "close live=%d\n", live);
    if (getenv("FAIL_CLOSE")) {
        errno = EINTR;
        return -1;
    }
    return 0;
}

#define read short_read
#define malloc allocate_block
#define free release_block
#define close checked_close
