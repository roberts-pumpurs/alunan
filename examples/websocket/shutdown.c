#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <signal.h>
#include <time.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <unistd.h>

// For this test only, hold one echo on each worker inside send. The driver
// opens the next connection only after seeing the previous worker arrive.
static void report(char event) {
  if (write(STDOUT_FILENO, &event, 1) != 1)
    abort();
}

static _Thread_local int sends, elapsed_ms;
static ssize_t signal_send(int fd, const void *buf, size_t n, int flags) {
  const char *mode = getenv("TRACE_WORKERS");
  if (mode) {
    // Advance after each pong. Receiving the second ping refreshes the
    // ordinary progress timer but must leave only 21 ms for the message.
    if (!strcmp(mode, "fragment") && n == 2 && !memcmp(buf, "\x8a\x00", 2))
      elapsed_ms = elapsed_ms ? 29979 : 15000;
    if (!strcmp(mode, "write")) {
      if (n == 2 && !memcmp(buf, "\x81\x05", 2))
        elapsed_ms = 29979;
      if (n == 5 && !memcmp(buf, "hello", 5))
        return send(fd, buf, 2, flags);
      if (n == 3 && !memcmp(buf, "llo", 3)) {
        if (elapsed_ms != 29979)
          abort();
        errno = EAGAIN;
        return -1;
      }
    }
    if (!strcmp(mode, "runnable")) {
      sends++;
      return send(fd, buf, n ? 1 : 0, flags);
    }
    if (n == 8 && !memcmp(buf, "together", 8)) {
      char release;
      report('E');
      if (read(STDIN_FILENO, &release, 1) != 1 || release != 'R')
        abort();
    }
    return send(fd, buf, n, flags);
  }
  if (n == 2 && !memcmp(buf, "\x88\x02", 2))
    raise(SIGTERM);
  if (n == 5 && !memcmp(buf, "hello", 5))
    return send(fd, buf, 2, flags);
  if (n == 3 && !memcmp(buf, "llo", 3)) {
    raise(SIGTERM);
    errno = EAGAIN;
    return -1;
  }
  return send(fd, buf, n, flags);
}
#define send signal_send

// Each worker has one live task in this scenario. Verify the base, length
// and releasing thread before reporting a successful unmap.
static _Thread_local void *task;
static _Thread_local size_t task_size;
// A partial upgrade crosses a line boundary at 9.979 seconds. The
// scheduler must give the incomplete second line only the last 21 ms.
static ssize_t trace_recv(int fd, void *buf, size_t n, int flags) {
  ssize_t received = recv(fd, buf, n, flags);
  const char *mode = getenv("TRACE_WORKERS");
  if (received > 0 && mode && !strcmp(mode, "upgrade"))
    elapsed_ms = 9979;
  return received;
}
#define recv trace_recv

static _Thread_local int interrupted, previous_sends;
static _Thread_local int pressure;
static int test_accept(int fd, struct sockaddr *addr, socklen_t *len) {
  const char *mode = getenv("TRACE_WORKERS");
  if (!pressure && mode && !strcmp(mode, "pressure")) {
    pressure = 1;
    errno = ENFILE;
    return -1;
  }
  return accept(fd, addr, len);
}
#define accept test_accept

static int test_clock(clockid_t id, struct timespec *t) {
  if (pressure == 1 && id == CLOCK_MONOTONIC) {
    *t = (struct timespec){0};
    return 0;
  }
  const char *mode = getenv("TRACE_WORKERS");
  if (mode && (!strcmp(mode, "upgrade") || !strcmp(mode, "write") ||
               !strcmp(mode, "fragment")) && id == CLOCK_MONOTONIC) {
    t->tv_sec = 1 + elapsed_ms / 1000;
    t->tv_nsec = (elapsed_ms % 1000) * 1000000;
    return 0;
  }
  int rc = clock_gettime(id, t);
  if (!rc && id == CLOCK_MONOTONIC && interrupted)
    t->tv_sec += 11;
  return rc;
}
// Fail a poll at the dispatch boundary. A ready task must resume, or an
// expired read must close, before the next poll on this worker.
static int test_poll(struct pollfd *fds, nfds_t n, int timeout) {
  const char *mode = getenv("TRACE_WORKERS");
  if (pressure == 1) {
    // Nothing else is live. A readable listener here would spin.
    report(!n && timeout == 100 ? 'P' : 'X');
    pressure = 2;
  }
  if (task && (elapsed_ms == 9979 || elapsed_ms == 29979)) {
    report(timeout == 21 ? 'T' : 'X');
    elapsed_ms = elapsed_ms == 29979 ? 30000 : 10000;
    errno = EINTR;
    return -1;
  }
  if (task && mode && ((!strcmp(mode, "runnable") && !timeout) ||
                       !strcmp(mode, "deadline"))) {
    if (previous_sends == sends && (interrupted || sends)) {
      report('X');
      raise(SIGTERM);
    } else {
      report('I');
    }
    previous_sends = sends;
    interrupted = !strcmp(mode, "deadline");
    errno = EINTR;
    return -1;
  }
  return poll(fds, n, timeout);
}
#define clock_gettime test_clock
#define poll test_poll

static void *trace_map(void *addr, size_t size, int prot, int flags, int fd,
                       off_t offset) {
  void *p = mmap(addr, size, prot, flags, fd, offset);
  if (p != MAP_FAILED && getenv("TRACE_WORKERS")) {
    if (task)
      abort();
    task = p;
    task_size = size;
    report('M');
  }
  return p;
}
static int trace_guard(void *addr, size_t size, int prot) {
  const char *mode = getenv("TRACE_WORKERS");
  if (mode && !strcmp(mode, "guard")) {
    errno = ENOMEM;
    return -1;
  }
  return mprotect(addr, size, prot);
}
static int trace_unmap(void *addr, size_t size) {
  if (!getenv("TRACE_WORKERS"))
    return munmap(addr, size);
  if (addr != task || size != task_size || munmap(addr, size))
    abort();
  task = NULL;
  report('U');
  return 0;
}
#define mmap trace_map
#define mprotect trace_guard
#define munmap trace_unmap

// Reject a socket before it has a task. Simulate a close that consumed
// the descriptor but reported EINTR. A second close could hit a new owner.
static _Thread_local int rejected = -1;
static int reject_option(int fd, int level, int name, const void *value,
                         socklen_t len) {
  if (level == IPPROTO_TCP && name == TCP_NODELAY && getenv("FAIL_ADOPTION")) {
    rejected = fd;
    errno = EINVAL;
    return -1;
  }
  return setsockopt(fd, level, name, value, len);
}
static int fail_release(int fd) {
  if (fd != rejected)
    return close(fd);
  if (close(fd))
    abort();
  raise(SIGTERM);
  errno = EINTR;
  return -1;
}
#define setsockopt reject_option
#define close fail_release
