#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <poll.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>

// Fail the next deadline after each observable step. A second transfer
// would consume or send bytes the Alunan caller never accounted for.
static int fail_clock;
static time_t seconds = 10;
static int test_clock(clockid_t id, struct timespec *t) {
  assert(id == CLOCK_MONOTONIC);
  if (fail_clock) {
    fail_clock = 0;
    errno = EACCES;
    return -1;
  }
  *t = (struct timespec){.tv_sec = seconds};
  return 0;
}
static int test_connect(int fd, const struct sockaddr *addr, socklen_t len) {
  return 0;
}
static int test_poll(struct pollfd *fds, nfds_t n, int timeout) {
  assert(n == 1);
  fds[0].revents = fds[0].events;
  if (fds[0].events == POLLIN)
    fail_clock = 1;
  else {
    assert(fds[0].events == POLLOUT);
    seconds += 3;
  }
  return 1;
}
static ssize_t test_recv(int fd, void *p, size_t n, int flags) {
  static int received;
  assert(!received && n >= 3);
  received = 1;
  memcpy(p, "abc", 3);
  fail_clock = 1;
  return 3;
}
static ssize_t test_send(int fd, const void *p, size_t n, int flags) {
  if (n == 5 && !memcmp(p, "short", 5)) {
    seconds++;
    return 2;
  }
  if ((n == 4 && !memcmp(p, "late", 4)) || (n == 7 && !memcmp(p, "stalled", 7))) {
    static int attempts;
    attempts++;
    assert(attempts == (n == 4 ? 1 : 2));
    errno = EAGAIN;
    return -1;
  }
  if (n == 6 && !memcmp(p, "signal", 6)) {
    static int interrupted;
    assert(!interrupted);
    interrupted = 1;
    seconds += 3;
    errno = EINTR;
    return -1;
  }
  assert(n == 5 && !memcmp(p, "abcde", 5));
  fail_clock = 1;
  return 2;
}
#define clock_gettime test_clock
#define connect test_connect
#define poll test_poll
#define recv test_recv
#define send test_send
