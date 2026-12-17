#include <stdio.h>
#include <stdlib.h>

static int attempts;

static ssize_t scripted_write(int fd, const void *bytes, size_t count) {
    if (fd != STDOUT_FILENO) abort();
    fprintf(stderr, "%.*s ", (int)count, (const char *)bytes);
    switch (++attempts) {
    case 1: fputs("2 ", stderr); return 2;
    case 2:
    case 4:
        fputs("block ", stderr);
        errno = EAGAIN;
        return -1;
    case 3: fputs("1 ", stderr); return 1;
    case 5:
        if (!strcmp(getenv("OUTCOME"), "broken")) {
            fputs("pipe ", stderr);
            errno = EPIPE;
            return -1;
        }
        fputs("3 ", stderr);
        return 3;
    default: abort();
    }
}

static void parked(Task *s) {
    fputs("park ", stderr);
    if (attempts == 4 && !strcmp(getenv("OUTCOME"), "cancelled")) raise(SIGTERM);
}

static void resumed(Task *s) {
    fputs(atomic_load(&stopping) ? "stop " : "ready ", stderr);
}
