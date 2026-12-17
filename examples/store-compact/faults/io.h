#include "../../store-publication/faults/io.h"

// macOS also uses three-argument openat for the source file.
#undef openat
#define select_open(_1, _2, _3, _4, fn, ...) fn
#define openat(...) select_open(__VA_ARGS__, reserve, openat, unused)(__VA_ARGS__)

#undef read
static int source_fd = -1;
static ssize_t source_read(int fd, void *data, size_t size) {
    source_fd = fd;
    ssize_t n = read(fd, data, size);
    if (fd > STDERR_FILENO && !n && fault("read"))
        return fail_io();
    return n;
}
#define read source_read

#undef close
static int compact_close(int fd) {
    if (fd != source_fd)
        return release_fd(fd);
    source_fd = -1;
    int result = close(fd);
    if (!result && fault("read-close"))
        return fail_io();
    return result;
}
#define close compact_close
