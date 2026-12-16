#define _GNU_SOURCE
#include <errno.h>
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
  if (id == CLOCK_MONOTONIC) {
    errno = EACCES;
    return -1;
  }
  *t = (struct timespec){.tv_nsec = 1000000000};
  return 0;
}
#define getentropy sample
#define clock_gettime now
