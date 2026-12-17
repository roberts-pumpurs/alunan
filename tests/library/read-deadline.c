#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <poll.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>

static int elapsed, fail_next_clock;
static int sample(clockid_t id, struct timespec *now) {
  assert(id == CLOCK_MONOTONIC);
  if (fail_next_clock) {
    fail_next_clock = 0;
    errno = EACCES;
    return -1;
  }
  *now = (struct timespec){.tv_nsec = elapsed * 1000000};
  // Once late readiness has been rejected, fail the next deadline request.
  if (elapsed == 50) {
    fail_next_clock = 1;
    elapsed++;
  }
  return 0;
}
static int connected(int fd, const struct sockaddr *addr, socklen_t len) {
  return 0;
}
static ssize_t receive(int fd, void *p, size_t n, int flags) {
  if (elapsed == 0) {
    assert(n >= 3);
    memcpy(p, "abc", 3);
    elapsed = 25;
    return 3;
  }
  assert(elapsed == 25);
  elapsed += 4;
  errno = EAGAIN;
  return -1;
}
static int interrupt_poll(struct pollfd *fds, nfds_t n, int timeout) {
  assert(n == 1 && fds[0].events == POLLIN && timeout == 50 - elapsed);
  if (elapsed == 29) {
    elapsed += 13;
    errno = EINTR;
    return -1;
  }
  // Readiness at the deadline must not trigger another recv.
  assert(elapsed == 42);
  elapsed = 50;
  fds[0].revents = POLLIN;
  return 1;
}
#define clock_gettime sample
#define connect connected
#define recv receive
#define poll interrupt_poll
