#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int fault(const char *name) {
    return !strcmp(getenv("STORE_FAULT"), name);
}

static void event(char code) {
    if (write(atoi(getenv("STORE_TRACE")), &code, 1) != 1)
        _exit(99);
}

static ssize_t store_read(int fd, void *data, size_t size) {
    if (fd > STDERR_FILENO && fault("read")) {
        event('R');
        errno = EIO;
        return -1;
    }
    ssize_t n = read(fd, data, size);
    if (fd == STDIN_FILENO && n == 0 && fault("eof")) {
        event('E');
        errno = EIO;
        return -1;
    }
    return n;
}

static int append_fd = -1;
static ssize_t store_write(int fd, const void *data, size_t size) {
    static size_t written;
    if (fd == STDOUT_FILENO && fault("output")) {
        event('O');
        errno = EIO;
        return -1;
    }
    if (fd <= STDERR_FILENO)
        return write(fd, data, size);
    append_fd = fd;
    if (fault("zero")) {
        event('Z');
        return 0;
    }
    // Stop after the frame header and the first delete, before its replacement.
    const size_t cut = 14;
    if (fault("partial") || fault("kill-partial")) {
        if (written == cut) {
            event('F');
            errno = ENOSPC;
            return -1;
        }
        if (size > cut - written)
            size = cut - written;
    }
    if (fault("short") && size > 7)
        size = 7;
    ssize_t n = write(fd, data, size);
    if (n > 0) {
        written += n;
        event('W');
        if (fault("kill-partial") && written == cut)
            kill(getpid(), SIGKILL);
    }
    return n;
}

static int store_sync(int fd) {
    if (fd != append_fd)
        _exit(98);
    if (fault("kill-before-sync"))
        kill(getpid(), SIGKILL);
    event('S');
    if (fault("sync")) {
        errno = EIO;
        return -1;
    }
    return fsync(fd);
}

static int store_close(int fd) {
    if (fd != append_fd) {
        struct stat info;
        if (fstat(fd, &info))
            _exit(97);
        if ((S_ISREG(info.st_mode) && fault("read-close")) ||
            (S_ISDIR(info.st_mode) && fault("dir-close"))) {
            if (close(fd))
                _exit(96);
            event(S_ISDIR(info.st_mode) ? 'D' : 'R');
            errno = EIO;
            return -1;
        }
        return close(fd);
    }
    event('C');
    int result = close(fd);
    if (!result && fault("kill-whole"))
        kill(getpid(), SIGKILL);
    if (!result && fault("close")) {
        errno = EINTR;
        return -1;
    }
    return result;
}

#define read store_read
#define write store_write
#define fsync store_sync
#define close store_close
