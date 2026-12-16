#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <signal.h>
#include <string.h>
#include <sys/socket.h>

static ssize_t signal_send(int fd, const void *buf, size_t n, int flags) {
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

// Reject a socket before it has a task. Simulate a close that consumed
// the descriptor but reported EINTR. A second close could hit a new owner.
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <stdlib.h>
#include <unistd.h>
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
