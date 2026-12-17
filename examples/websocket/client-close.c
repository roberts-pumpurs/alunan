#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <unistd.h>

// Fail the first text frame after the HTTP upgrade.
static ssize_t test_send(int fd, const void *buf, size_t n, int flags) {
  if (getenv("FAIL_SEND") && n == 2 && *(const unsigned char *)buf == 0x81) {
    errno = EPIPE;
    return -1;
  }
  return send(fd, buf, n, flags);
}
#define send test_send

// Consume the descriptor but report a close failure. Reject any retry.
static int interrupted_close(int fd) {
  static int attempted;
  if (attempted++ || close(fd))
    abort();
  errno = EINTR;
  return -1;
}
#define close interrupted_close
