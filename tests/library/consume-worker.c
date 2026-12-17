#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <pthread.h>
#include <signal.h>
#include <stdlib.h>
#include <unistd.h>

static pthread_t parent;
static void *block;
static void mark(char state) {
  if (write(2, &state, 1) != 1)
    abort();
}
static void *allocate_block(size_t size) {
  parent = pthread_self();
  mark('a');
  return block = malloc(size);
}
static void release_block(void *ptr) {
  if (ptr) {
    if (ptr != block || !pthread_equal(parent, pthread_self()))
      abort();
    block = NULL;
    mark('r');
  }
  free(ptr);
}
static int start(pthread_t *thread, const pthread_attr_t *attr,
                 void *(*callback)(void *), void *arg) {
  if (getenv("FAIL_START"))
    return EAGAIN;
  return pthread_create(thread, attr, callback, arg);
}
static ssize_t observe(int fd, const void *data, size_t size) {
  if (fd == 1) {
    if (data != block)
      abort();
    if (pthread_equal(parent, pthread_self())) {
      mark('p');
    } else {
      mark('w');
      if (getenv("CANCEL") && raise(SIGTERM))
        abort();
    }
  }
  return write(fd, data, size);
}
static void aborted(int sig) {
  _Exit(86);
}
static int join(pthread_t thread, void **result) {
  int rc = pthread_join(thread, result);
  if (rc)
    return rc;
  if (getenv("FAIL_JOIN")) {
    if (signal(SIGABRT, aborted) == SIG_ERR)
      abort();
    mark('f');
    return EINVAL;
  }
  mark('j');
  return 0;
}
#define malloc allocate_block
#define free release_block
#define write observe
#define pthread_create start
#define pthread_join join
