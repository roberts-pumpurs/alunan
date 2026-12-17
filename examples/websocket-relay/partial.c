#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

// Inject one short downstream write, then fail before the rest of the payload.
static int upstream = -1, downstream = -1, failed;
static ssize_t partial_send(int fd, const void *buf, size_t n, int flags) {
  if (n == 4 && !memcmp(buf, "GET ", 4))
    upstream = fd;
  if (n == 13 && !memcmp(buf, "partial reply", 13)) {
    downstream = fd;
    return send(fd, buf, 2, flags);
  }
  if (fd == downstream && !failed) {
    if (n != 11 || memcmp(buf, "rtial reply", 11))
      abort();
    failed = 1;
    errno = EPIPE;
    return -1;
  }
  // An erroneous retry or close must remain visible on the wire.
  return send(fd, buf, n, flags);
}
static int partial_close(int fd) {
  int rc = close(fd);
  if (fd == upstream) {
    if (rc || !failed)
      abort();
    upstream = -1;
    if (getenv("FAIL_UPSTREAM_CLOSE")) {
      errno = EINTR;
      return -1;
    }
  } else if (fd == downstream && upstream != -1) {
    abort();
  }
  return rc;
}
#define send partial_send
#define close partial_close
