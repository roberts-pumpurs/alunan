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
  for (int i = 0; i < (getenv("ONE_CPU") ? 1 : 6); i++)
    CPU_SET_S(i, bytes, mask);
  return 0;
}
#define sched_getaffinity affinity
#else
static long processors(int key) {
  if (key == _SC_NPROCESSORS_ONLN)
    return getenv("ONE_CPU") ? 1 : 6;
  return sysconf(key);
}
#define sysconf processors
#endif

static pthread_t parent;
static char *block;
static size_t initialized;
static void *table;
static size_t started, joined, workers = 2;
static _Atomic unsigned arrived;

static void mark(char state) {
  if (write(2, &state, 1) != 1)
    abort();
}
static void *allocate_block(size_t size) {
  if (block || (size != 8 && size != 12))
    abort();
  initialized = size - 3;
  alarm(10);
  parent = pthread_self();
  mark('a');
  return block = malloc(size);
}
static void *allocate_table(size_t count, size_t width) {
  if (table || !count || count > 6)
    abort();
  if (getenv("FAIL_TABLE")) {
    mark('x');
    return NULL;
  }
  workers = count;
  mark('t');
  return table = calloc(count, width);
}
static void release_block(void *ptr) {
  if (!pthread_equal(parent, pthread_self()) || joined != started)
    abort();
  if (table && ptr == table) {
    table = NULL;
    mark('d');
    free(ptr);
    return;
  }
  if (table || ptr != block || memcmp(block + initialized, "XYZ", 3))
    abort();
  mark('r');
  free(ptr);
}
static int start(pthread_t *thread, const pthread_attr_t *attr,
                 void *(*callback)(void *), void *arg) {
  if ((started == 1 && getenv("FAIL_SECOND")) ||
      (started == 2 && getenv("FAIL_THIRD")))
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
  if (getenv("FAIL_JOIN") && joined == workers) {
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
    if (data != block || size != initialized || joined != started)
      abort();
    mark('p');
    return write(fd, data, size);
  }
  static const char *const slices[][6] = {
      [1] = {"AAAAA"},
      [2] = {"LL", "RRR"},
      [3] = {"AA", "BB", "C"},
      [6] = {"A", "B", "C", "D", "E", ""},
  };
  static const char *const records[6] = {"A|", "BB|", "CCC|"};
  const char *const *expected = initialized == 9 ? records : slices[workers];
  unsigned part = 0;
  size_t offset = 0;
  for (size_t i = 0; i < workers; i++) {
    const char *slice = expected[i];
    if (!slice)
      abort();
    size_t len = strlen(slice);
    if (len ? (data == block + offset && size == len && !memcmp(data, slice, len))
            : (size == 5 && !memcmp(data, "empty", 5))) {
      part = 1u << i;
      break;
    }
    offset += len;
  }
  if (!part)
    abort();
  if (part == 1 && getenv("CANCEL") && raise(SIGTERM))
    abort();
  mark('w');
  // Keep every callback in its write until all slices have arrived.
  if (atomic_fetch_or(&arrived, part) & part)
    abort();
  while (atomic_load(&arrived) != (1u << workers) - 1)
    sched_yield();
  return size;
}

#define calloc allocate_table
#define malloc allocate_block
#define free release_block
#define write observe
#define pthread_create start
#define pthread_join join
