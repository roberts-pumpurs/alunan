#define _GNU_SOURCE
#include <assert.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>

static int elapsed;
static int sample(clockid_t id, struct timespec *now) {
  assert(id == CLOCK_MONOTONIC);
  *now = (struct timespec){.tv_nsec = elapsed * 1000000};
  return 0;
}
static int connected(int fd, const struct sockaddr *addr, socklen_t len) {
  return 0;
}
static ssize_t receive(int fd, void *p, size_t n, int flags) {
  static int next;
  static const char *chunks[] = {"a|bc\r", "\nxyZ\n", "old", "end", ""};
  assert(next < sizeof chunks / sizeof *chunks);
  const char *data = chunks[next++];
  if (next == 3)
    elapsed = 25;
  assert(strlen(data) <= n);
  memcpy(p, data, strlen(data));
  return strlen(data);
}
#define clock_gettime sample
#define connect connected
#define recv receive
