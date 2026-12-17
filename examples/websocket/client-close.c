#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
#include <time.h>

// Expire the response deadline with bytes still in the read-ahead buffer.
static int closing, expire;
static ssize_t test_recv(int fd, void *buf, size_t n, int flags) {
  ssize_t received = recv(fd, buf, n, flags);
  if (received > 0) {
    if (getenv("EXPIRE_UPGRADE"))
      expire = 11;
    if (closing && getenv("EXPIRE_CLOSE"))
      expire = 3;
  }
  return received;
}
static int test_clock(clockid_t id, struct timespec *t) {
  int rc = clock_gettime(id, t);
  if (!rc && expire && id == CLOCK_MONOTONIC)
    t->tv_sec += expire;
  return rc;
}
#define recv test_recv
#define clock_gettime test_clock

// Fail the first text frame after the HTTP upgrade.
static ssize_t test_send(int fd, const void *buf, size_t n, int flags) {
  if (n == 2 && *(const unsigned char *)buf == 0x88)
    closing = 1;
  if (getenv("FAIL_SEND") && n == 2 && *(const unsigned char *)buf == 0x81) {
    errno = EPIPE;
    return -1;
  }
  ssize_t sent = send(fd, buf, n, flags);
  // Two empty pings arrive in separate reads, fifteen seconds apart.
  if (sent > 0 && n == 2 && !memcmp(buf, "\x8a\x80", 2) && getenv("EXPIRE_REPLY"))
    expire += 15;
  const char *mode = getenv("EXPIRE_SEND");
  if (mode && sent > 0) {
    if (!strcmp(mode, "upgrade") && n == 4 && !memcmp(buf, "GET ", 4))
      expire = 10;
    if (sent == 2 && n == 2 &&
        ((!strcmp(mode, "pong") && !memcmp(buf, "\x8a\x81", 2)) ||
         (!strcmp(mode, "close") && !memcmp(buf, "\x88\x82", 2))))
      expire = 30;
    if (!strcmp(mode, "frame")) {
      static size_t left = 16384;
      if (n == left) {
        left -= (size_t)sent;
        if (!left)
          expire = 30;
      }
    }
  }
  return sent;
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
