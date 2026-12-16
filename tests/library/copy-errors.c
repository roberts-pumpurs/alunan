#define _GNU_SOURCE
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static ssize_t input_step(int fd, void *p, size_t n) {
  static int step;
  if (n != 5 || ++step > 6)
    abort();
  if (step == 2) {
    errno = EAGAIN;
    return -1;
  }
  memcpy(p, "abcde", n);
  return n;
}
static ssize_t output_step(int fd, const void *p, size_t n) {
  static int step;
  static const char *expected[] = {"abcde", "cde", "de",    "abcde",
                                   "abcde", "cde", "abcde", "abcde"};
  if (step >= sizeof expected / sizeof *expected ||
      n != strlen(expected[step]) || memcmp(p, expected[step], n))
    abort();
  switch (++step) {
  case 1:
  case 5:
    return 2;
  case 2:
    return 1;
  case 3:
  case 4:
    return n;
  case 6:
    errno = EDQUOT;
    return -1;
  case 7:
    return 0;
  default:
    return n + 1;
  }
}
#define read input_step
#define write output_step
