#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

static ssize_t scripted_write(int fd, const void *bytes, size_t count) {
    static int calls;
    if (++calls > 2) abort();
    fwrite(bytes, 1, count, stdout);
    putchar('\n');
    if (calls == 1) return 2;
    int reply = atoi(getenv("SECOND_WRITE"));
    if (reply < 0) errno = EPIPE;
    return reply;
}
