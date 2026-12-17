#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <poll.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <unistd.h>

// Keep real descriptors but control connection setup, adoption and close.
static int attempt, active = -1;
static void check_released(void) { assert(active == -1 && attempt == 12); }

static int test_socket(int family, int type, int protocol) {
  assert(active == -1);
  if (++attempt == 1)
    assert(!atexit(check_released));
  if (attempt == 3) {
    errno = 1234;
    return -1;
  }
  active = socket(family, type, protocol);
  assert(active >= 0);
  return active;
}
static int test_connect(int fd, const struct sockaddr *addr, socklen_t len) {
  assert(fd == active);
  if (attempt == 12) {
    raise(SIGTERM);
    errno = EINPROGRESS;
    return -1;
  }
  if (attempt == 4 || attempt == 6) {
    errno = attempt == 4 ? EINPROGRESS : ETIMEDOUT;
    return -1;
  }
  return 0;
}
static int test_poll(struct pollfd *fds, nfds_t n, int timeout) {
  if (n == 1 && fds[0].fd == active) {
    fds[0].revents = POLLERR;
    return 1;
  }
  return poll(fds, n, timeout);
}
static int test_error(int fd, int level, int name, void *value, socklen_t *len) {
  assert(fd == active && name == SO_ERROR && attempt == 4);
  *(int *)value = ECONNREFUSED;
  return 0;
}
static int test_adopt(int fd, int level, int name, const void *value, socklen_t len) {
  assert(fd == active);
  if (attempt == 5) {
    errno = 2345;
    return -1;
  }
  return 0;
}
static int test_close(int fd) {
  assert(active >= 0 && fd == active);
  active = -1;
  assert(!close(fd));
  if (attempt == 2 || attempt == 4 || attempt == 5 || attempt == 9) {
    errno = attempt == 4 ? EINTR : 4321;
    return -1;
  }
  return 0;
}
#define socket test_socket
#define connect test_connect
#define poll test_poll
#define getsockopt test_error
#define setsockopt test_adopt
#define close test_close
