#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

// One connection per test process. Leave scheduling, read-ahead, signal
// handling and descriptor cleanup in the real provider.
static ssize_t test_transfer(int fd, void *data, size_t n, int flags, int writing) {
  static _Thread_local size_t confirmed[2];
  static _Thread_local int stopped;
  size_t limit = strtoul(getenv(writing ? "TEST_WRITE" : "TEST_READ"), NULL, 10);
  if (n > limit)
    n = limit;
  const char *cause = getenv(writing ? "TEST_SEND_FAULT" : "TEST_RECV_FAULT");
  if (cause) {
    if (stopped)
      abort();
    size_t left = strtoul(getenv("TEST_AFTER"), NULL, 10) - confirmed[writing];
    if (!left) {
      stopped = 1;
      if (write(STDOUT_FILENO, "!", 1) != 1)
        abort();
      if (!strcmp(cause, "eof") || !strcmp(cause, "writeZero"))
        return 0;
      errno = !strncmp(cause, "cancel", 6) ? ECANCELED : ETIMEDOUT;
      return -1;
    }
    if (n > left)
      n = left;
  }
  ssize_t count = writing ? send(fd, data, n, flags) : recv(fd, data, n, flags);
  if (count > 0)
    confirmed[writing] += (size_t)count;
  return count;
}

#define recv(fd, data, n, flags) test_transfer(fd, data, n, flags, 0)
#define send(fd, data, n, flags) test_transfer(fd, (void *)(data), n, flags, 1)
