#define _GNU_SOURCE
#include <errno.h>
#include <stdint.h>
#include <string.h>
#include <sys/random.h>
#include <time.h>
#include <unistd.h>
static int sample(void *p, size_t n) {
  static int calls;
  if (++calls == 2) {
    errno = 99;
    return -1;
  }
  memset(p, 1, n);
  return 0;
}
static int now(clockid_t id, struct timespec *t) {
  static size_t mono, wall;
  static const struct timespec marks[] = {{1, 0},
                                          {1, 0},
                                          {0, 999999999},
                                          {18446744073, 709551615},
                                          {18446744073, 709551616},
                                          {-1, 0}};
  static const struct timespec readings[] = {
      {0, 1000000000}, {0, -1},        {1, 0},
      {-1, 999999999}, {INT64_MIN, 0}, {INT64_MAX, 999999999}};
  if (id == CLOCK_MONOTONIC) {
    if (mono < sizeof marks / sizeof marks[0]) {
      *t = marks[mono++];
      return 0;
    }
    errno = EACCES;
    return -1;
  }
  if (wall == sizeof readings / sizeof readings[0])
    return -1;
  *t = readings[wall++];
  return 0;
}
#ifdef __linux__
static ssize_t sample_random(void *p, size_t n, unsigned flags) {
  if (flags != 0 || n != 256)
    __builtin_trap();
  return sample(p, n) ? -1 : (ssize_t)n;
}
#define getrandom sample_random
#else
#define getentropy sample
#endif
#define clock_gettime now
