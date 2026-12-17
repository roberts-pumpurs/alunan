#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <assert.h>
#include <errno.h>
#include <poll.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

// Keep the first task's upstream connect or write pending until a second
// task reaches its own upstream. The outer control socket stays live.
static int opened, held = -1;
static int test_connect(int fd, const struct sockaddr *addr, socklen_t len) {
  int rc = connect(fd, addr, len);
  if (++opened == 2) {
    held = fd;
    if (!strcmp(getenv("PARK"), "connect")) {
      assert(!rc || errno == EINPROGRESS);
      errno = EINPROGRESS;
      return -1;
    }
  }
  return rc;
}
static int blocked;
static ssize_t test_send(int fd, const void *buf, size_t n, int flags) {
  if (fd == held && !blocked && !strcmp(getenv("PARK"), "write")) {
    blocked = 1;
    errno = EAGAIN;
    return -1;
  }
  return send(fd, buf, n, flags);
}
static int test_poll(struct pollfd *fds, nfds_t n, int timeout) {
  if (opened == 2 && (blocked || !strcmp(getenv("PARK"), "connect"))) {
    for (nfds_t i = 0; i < n; i++) {
      if (fds[i].fd == held && fds[i].events == POLLOUT) {
        assert(n > 1);
        static int parked;
        if (!parked++) {
          if (write(STDERR_FILENO, "P", 1) != 1)
            abort();
        }
        fds[i].fd = -1;
        int result = poll(fds, n, timeout);
        fds[i].fd = held;
        return result;
      }
    }
    abort();
  }
  return poll(fds, n, timeout);
}
#define connect test_connect
#define send test_send
#define poll test_poll
