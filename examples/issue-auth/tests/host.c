#define _GNU_SOURCE
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <sys/random.h>
#include <time.h>
#include <unistd.h>

static const char *scenario;
static int fills, readings;

static int sample(void *dest, size_t n) {
  if (++fills != 1 || n != 32)
    _Exit(20);
  if (!strcmp(scenario, "entropy-error")) {
    errno = EACCES;
    return -1;
  }
  unsigned char *bytes = dest;
  unsigned start = !strcmp(scenario, "restart") ? 16 : 240;
  for (size_t i = 0; i < n; ++i)
    bytes[i] = (unsigned char)(start + i);
  if (!strcmp(scenario, "duplicate"))
    memcpy(bytes + 16, bytes, 16);
  return 0;
}

#ifdef __linux__
static ssize_t sample_random(void *dest, size_t n, unsigned flags) {
  return sample(dest, n) ? -1 : (ssize_t)n;
}
#define getrandom sample_random
#else
#define getentropy sample
#endif

static int now(clockid_t clock, struct timespec *t) {
  if (clock != CLOCK_MONOTONIC)
    _Exit(21);
  ++readings;
  if (!strcmp(scenario, "issue-clock-error") ||
      (readings > 1 && !strcmp(scenario, "authorize-clock-error"))) {
    errno = EACCES;
    return -1;
  }
  *t = (struct timespec){123, 5};
  if (readings > 1) {
    if (!strcmp(scenario, "before"))
      *t = (struct timespec){423, 4};
    if (!strcmp(scenario, "at"))
      *t = (struct timespec){423, 5};
    if (!strcmp(scenario, "after"))
      *t = (struct timespec){423, 6};
    if (!strcmp(scenario, "reversed"))
      *t = (struct timespec){123, 4};
  }
  return 0;
}

#define clock_gettime now
#define main caller_main
#include "caller.c"
#undef main

int main(int argc, char **argv) {
  scenario = getenv("SCENARIO");
  int status = caller_main(argc, argv);
  if (!strcmp(scenario, "sample") && (fills != 1 || readings != 1))
    return 22;
  return status;
}
