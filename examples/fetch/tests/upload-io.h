#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <unistd.h>

static int upload_fd = -1;

static ssize_t short_send(int fd, const void *buf, size_t count, int flags) {
    upload_fd = fd;
    return send(fd, buf, count > 2 ? 2 : count, flags);
}

static int checked_close(int fd) {
    int result = close(fd);
    if (fd == upload_fd && getenv("ALUNAN_TEST_FAIL_CLOSE")) {
        errno = EIO;
        return -1;
    }
    return result;
}

#define send short_send
#define close checked_close
