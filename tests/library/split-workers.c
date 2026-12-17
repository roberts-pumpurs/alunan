#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#ifdef __linux__
static int affinity(pid_t pid, size_t bytes, cpu_set_t *mask) {
  CPU_ZERO_S(bytes, mask);
  CPU_SET_S(0, bytes, mask);
  if (!getenv("ONE_CPU"))
    CPU_SET_S(1, bytes, mask);
  return 0;
}
#define sched_getaffinity affinity
#else
static long processors(int key) {
  if (key == _SC_NPROCESSORS_ONLN)
    return getenv("ONE_CPU") ? 1 : 2;
  return sysconf(key);
}
#define sysconf processors
#endif

static pthread_t parent;
static char *block;
static int started, joined;
static _Atomic unsigned arrived;

static void mark(char state) {
  if (write(2, &state, 1) != 1)
    abort();
}
static void *allocate_block(size_t size) {
  if (block || size != 8)
    abort();
  alarm(10);
  parent = pthread_self();
  mark('a');
  return block = malloc(size);
}
static void release_block(void *ptr) {
  if (ptr != block || !pthread_equal(parent, pthread_self()) ||
      joined != started || memcmp(block + 5, "XYZ", 3))
    abort();
  mark('r');
  free(ptr);
}
static int start(pthread_t *thread, const pthread_attr_t *attr,
                 void *(*callback)(void *), void *arg) {
  if (started == 1 && getenv("FAIL_SECOND"))
    return EAGAIN;
  int rc = pthread_create(thread, attr, callback, arg);
  if (!rc) {
    started++;
    mark('+');
  }
  return rc;
}
static void aborted(int sig) {
  _Exit(86);
}
static int join(pthread_t thread, void **result) {
  int rc = pthread_join(thread, result);
  if (rc)
    return rc;
  joined++;
  if (getenv("FAIL_JOIN") && joined == 2) {
    if (signal(SIGABRT, aborted) == SIG_ERR)
      abort();
    mark('f');
    return EINVAL;
  }
  mark('j');
  return 0;
}
static ssize_t observe(int fd, const void *data, size_t size) {
  if (fd != 1)
    return write(fd, data, size);
  if (pthread_equal(parent, pthread_self())) {
    if (data != block || size != 5 || joined != started)
      abort();
    mark('p');
    return write(fd, data, size);
  }
  unsigned part;
  if (data == block && size == 2 && !memcmp(data, "LL", 2))
    part = 1;
  else if (data == block + 2 && size == 3 && !memcmp(data, "RRR", 3))
    part = 2;
  else
    abort();
  if (part == 1 && getenv("CANCEL") && raise(SIGTERM))
    abort();
  mark('w');
  // Neither callback can return until both writes are in progress.
  if (atomic_fetch_or(&arrived, part) & part)
    abort();
  while (atomic_load(&arrived) != 3)
    sched_yield();
  return size;
}

#define malloc allocate_block
#define free release_block
#define write observe
#define pthread_create start
#define pthread_join join
