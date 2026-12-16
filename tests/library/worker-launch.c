#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <pthread.h>
#include <stdlib.h>
#include <unistd.h>

// Include CPU 2048 even when only two CPUs are available.
#ifdef __linux__
#include <sched.h>
static int affinity(pid_t pid, size_t bytes, cpu_set_t *mask) {
  if (bytes < CPU_ALLOC_SIZE(2049)) {
    errno = EINVAL;
    return -1;
  }
  CPU_ZERO_S(bytes, mask);
  CPU_SET_S(2048, bytes, mask);
  int low = getenv("PARTIAL_START") ? 1024 : 1;
  for (int i = 0; i < low; ++i)
    CPU_SET_S(i, bytes, mask);
  return 0;
}
#define sched_getaffinity affinity
#else
static long processors(int key) {
  if (key == _SC_NPROCESSORS_ONLN)
    return getenv("PARTIAL_START") ? 1025 : 2;
  return sysconf(key);
}
#define sysconf processors
#endif

static int started;
static int start(pthread_t *thread, const pthread_attr_t *attr,
                 void *(*callback)(void *), void *arg) {
  if (started == 2)
    return EAGAIN;
  int rc = pthread_create(thread, attr, callback, arg);
  if (!rc) {
    started++;
    if (write(2, "+", 1) != 1)
      abort();
  }
  return rc;
}
static int join(pthread_t thread, void **result) {
  int rc = pthread_join(thread, result);
  if (!rc && write(2, "-", 1) != 1)
    abort();
  return rc;
}
#define pthread_create start
#define pthread_join join

static void *table;
static void *allocate_table(size_t count, size_t width) {
  if (getenv("FAIL_TABLE"))
    return NULL;
  return table = calloc(count, width);
}
static void release_table(void *ptr) {
  if (ptr && ptr == table) {
    table = NULL;
    if (write(2, "r", 1) != 1)
      abort();
  }
  free(ptr);
}
#define calloc allocate_table
#define free release_table
