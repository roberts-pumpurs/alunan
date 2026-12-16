#define _GNU_SOURCE
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static ssize_t failed(int code) {
  errno = code;
  return -1;
}

static ssize_t input_step(int fd, void *p, size_t n) {
  static int step;
  if (fd != STDIN_FILENO)
    abort();
  switch (++step) {
  case 1:
    return failed(EINTR);
  case 2:
    if (n != 4)
      abort();
    memcpy(p, "ab", 2);
    return 2;
  case 3:
    if (n != 2)
      abort();
    return failed(EAGAIN);
  case 4:
    if (n != 4)
      abort();
    memcpy(p, "cdef", 4);
    return 4;
  case 5:
    if (n != 1)
      abort();
    return failed(EPERM);
  case 6:
    return failed(ETIMEDOUT);
  case 7:
    return failed(ECANCELED);
  case 8:
    return failed(ECONNRESET);
  case 9:
    return failed(ENOTCONN);
  case 10:
    return n + 1;
  default:
    abort();
  }
}

static ssize_t output_step(int fd, const void *p, size_t n) {
  static int step;
  static const char *expected[] = {"first", "first", "rst", "next", "\n",
                                   "\n",    "zero",  "ero", "a", "b", "c",
                                   "d", "bad"};
  if (fd == STDERR_FILENO && step == sizeof expected / sizeof *expected &&
      n == 10 && !memcmp(p, "diagnostic", n))
    return n;
  if (fd != STDOUT_FILENO || step >= sizeof expected / sizeof *expected ||
      n != strlen(expected[step]) || memcmp(p, expected[step], n))
    abort();
  switch (++step) {
  case 1:
    return failed(EINTR);
  case 2:
    return 2;
  case 3:
    return failed(EPIPE);
  case 4:
    return 4;
  case 5:
    return failed(ENOSPC);
  case 6:
    return 0;
  case 7:
    return 1;
  case 8:
    return 0;
  case 9:
    return failed(ETIMEDOUT);
  case 10:
    return failed(ECANCELED);
  case 11:
    return failed(ECONNRESET);
  case 12:
    return failed(ENOTCONN);
  default:
    return n + 1;
  }
}
#define read input_step
#define write output_step
