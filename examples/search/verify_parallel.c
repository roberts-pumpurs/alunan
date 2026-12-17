#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <assert.h>
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static pthread_t parent;
static pthread_key_t label;
static const char *first;
static unsigned max_workers;
static _Atomic unsigned arrived, finished;
static _Atomic size_t batch;
static unsigned started, joined, blocks;
static int input_file = -1;

static void after_joins(void) {
  assert(pthread_equal(parent, pthread_self()));
  assert(started == joined);
}

static void cleanup(void) {
  after_joins();
  assert(!blocks && input_file == -1);
  if (first)
    assert(started == 2 && finished == 2);
  if (getenv("FAIL_SECOND"))
    assert(started == 1);
  if (max_workers)
    assert(started >= max_workers);
  fprintf(stderr, "joined %u, clean\n", joined);
}

// A thread's destructor runs after the entire worker callback has returned.
static void completed(void *value) {
  assert(write(2, value, 1) == 1);
  atomic_fetch_add(&finished, 1);
}

__attribute__((constructor)) static void observe_search(void) {
  parent = pthread_self();
  first = getenv("FIRST");
  if (getenv("MAX_WORKERS"))
    max_workers = atoi(getenv("MAX_WORKERS"));
  assert(!pthread_key_create(&label, completed));
  assert(!atexit(cleanup));
}

static void observe_match(const unsigned char *data, size_t len) {
  if (max_workers) {
    assert(!pthread_equal(parent, pthread_self()));
    size_t before = atomic_fetch_add(&batch, len + 1);
    if (before && before + len + 1 > 65536) {
      fprintf(stderr, "batch already has %zu bytes, adding %zu\n", before, len + 1);
      _Exit(3);
    }
  }
  if (!first)
    return;
  assert(!pthread_equal(parent, pthread_self()));
  assert(len == 5 && !memcmp(data + 1, " hit", 4));
  assert(data[0] == 'A' || data[0] == 'B');
  assert(!pthread_setspecific(label, data[0] == 'A' ? "A" : "B"));
  unsigned bit = data[0] == 'A' ? 1 : 2;
  assert(!(atomic_fetch_or(&arrived, bit) & bit));
  while (arrived != 3)
    sched_yield();
  if (data[0] == *first) {
    if (getenv("CANCEL"))
      assert(!raise(SIGINT));
  } else {
    while (!finished)
      sched_yield();
  }
}

static int start_worker(pthread_t *thread, const pthread_attr_t *attr,
                        void *(*callback)(void *), void *arg) {
  assert(pthread_equal(parent, pthread_self()) && started - joined < 2);
  if (max_workers)
    assert(started - joined < max_workers);
  if (started == 1 && getenv("FAIL_SECOND"))
    return EAGAIN;
  int rc = pthread_create(thread, attr, callback, arg);
  if (!rc)
    started++;
  return rc;
}

static int join_worker(pthread_t thread, void **result) {
  assert(pthread_equal(parent, pthread_self()));
  int rc = pthread_join(thread, result);
  if (!rc && ++joined == started)
    batch = 0;
  return rc;
}

static void *track(void *ptr) {
  after_joins();
  blocks += ptr != NULL;
  return ptr;
}

static void release_block(void *ptr) {
  after_joins();
  blocks -= ptr != NULL;
  free(ptr);
}

static ssize_t read_file(int fd, void *data, size_t size) {
  after_joins();
  assert(input_file == -1 || input_file == fd);
  if (input_file == fd && getenv("FAIL_READ")) {
    errno = EIO;
    return -1;
  }
  input_file = fd;
  return read(fd, data, size);
}

static int close_fd(int fd) {
  after_joins();
  int rc = close(fd);
  if (input_file == fd && !rc)
    input_file = -1;
  return rc;
}

static ssize_t write_output(int fd, const void *data, size_t size) {
  if (fd == 1) {
    after_joins();
    if (first)
      assert(finished == 2);
  }
  return write(fd, data, size);
}

#define pthread_create start_worker
#define pthread_join join_worker
#define malloc(size) track(malloc(size))
#define calloc(count, width) track(calloc(count, width))
#define free release_block
#define read read_file
#define close close_fd
#define write write_output
