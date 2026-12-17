#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <stdlib.h>
#include <unistd.h>

static int observed = -1;

static ssize_t observed_read(int fd, void *data, size_t size) {
    if (observed == fd && getenv("FAIL_READ")) {
        errno = EIO;
        return -1;
    }
    observed = fd;
    return read(fd, data, size > 7 ? 7 : size);
}

static int observed_close(int fd) {
    int result = close(fd);
    if (fd == observed) {
        if (result || write(2, "closed\n", 7) != 7)
            abort();
        if (getenv("FAIL_CLOSE")) {
            errno = EINTR;
            return -1;
        }
    }
    return result;
}

#define read observed_read
#define close observed_close
