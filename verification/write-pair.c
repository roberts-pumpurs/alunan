static struct {
    Task *task;
    int attempts;
} writers[2];

static int writer_id(Task *task) {
    for (int i = 0; i < 2; i++) {
        if (!writers[i].task) writers[i].task = task;
        if (writers[i].task == task) return i;
    }
    abort();
}

static ssize_t scripted_write(int fd, const void *bytes, size_t count) {
    if (fd != STDOUT_FILENO || !current_task) abort();
    int i = writer_id(current_task);
    fprintf(stderr, "%c %.*s ", 'a' + i, (int)count, (const char *)bytes);
    switch (++writers[i].attempts) {
    case 1:
        fprintf(stderr, "%d\n", 2 + i);
        return 2 + i;
    case 2:
        fputs("block\n", stderr);
        errno = EAGAIN;
        return -1;
    case 3:
        fprintf(stderr, "%zu\n", count);
        return count;
    default: abort();
    }
}

static void parked(Task *s) {
    int i = writer_id(s);
    fprintf(stderr, "%c park\n", 'a' + i);
    if (i == 1 && !strcmp(getenv("OUTCOME"), "cancelled")) raise(SIGTERM);
}

static void resumed(Task *s) {
    fprintf(stderr, "%c %s\n", 'a' + writer_id(s),
            atomic_load(&stopping) ? "stop" : "ready");
}

static void released(Task *s) {
    if (!s->done || s->incoming.fd != -1 || s->mapping) abort();
    int i = writer_id(s);
    fprintf(stderr, "%c released\n", 'a' + i);
    const char *shutdown = i == 0 ? "a-ready-b-cancelled" : "b-ready-a-cancelled";
    if (!strcmp(getenv("OUTCOME"), shutdown)) raise(SIGTERM);
}

// Both wait on stdout. Let poll report only one writable entry at a time.
static int poll_output(Task *s) {
    if (!writers[1].task) return -1;
    Task *first = writers[getenv("OUTCOME")[0] == 'b'].task;
    return s == first || first->done ? s->wait_fd : -1;
}
