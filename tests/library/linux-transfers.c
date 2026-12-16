#define _GNU_SOURCE
#undef NDEBUG
#include <assert.h>
#include <errno.h>
#include <stdint.h>
#include <sys/mman.h>
#include <sys/random.h>
#include <unistd.h>

// Reserve the address range without committing any pages. The test
// substitutes the calls so even the largest transfer touches no data.
static const size_t limit = 0x7ffff000;
static size_t requested;
static ssize_t reported;
static size_t calls;
static const uint8_t *suffix;
static ssize_t input_count(int fd, void *p, size_t n) {
  assert(n == requested);
  calls++;
  return reported;
}
static ssize_t output_count(int fd, const void *p, size_t n) {
  if (suffix) {
    assert(p == suffix);
    if (calls == 0) {
      assert(n == limit);
      suffix += n;
    } else {
      assert(calls == 1 && n == 2);
      suffix = NULL;
    }
    calls++;
    return n;
  }
  return input_count(fd, (void *)p, n);
}
static ssize_t entropy_count(void *p, size_t n, unsigned flags) {
  assert(!flags && n == 4);
  calls++;
  return reported;
}

#define read input_count
#define write output_count
#define getrandom entropy_count
#define main streams_main
#include "streams.c"
#undef main

static void expect(Result r, Result expected) {
  assert(r.error == expected.error && r.value == expected.value);
}

int main(int argc, char **argv) {
  size_t len = limit + 2;
  uint8_t *base =
      mmap(NULL, len, PROT_NONE, MAP_ANONYMOUS | MAP_PRIVATE, -1, 0);
  assert(base != MAP_FAILED);
  Array dest = {base, len};
  Bytes src = {base, len};
  requested = limit;
  reported = 7;
  expect(read_input(&input_fd, dest), (Result){.value = 7});
  expect(Stdout_write(NULL, src), (Result){.value = 7});
  reported = limit + 1;
  Result bad_read = {.error = READ_ERROR, .value = IO_BINDING};
  Result bad_write = {.error = WRITE_ERROR, .value = IO_BINDING};
  expect(read_input(&input_fd, dest), bad_read);
  expect(Stdout_write(NULL, src), bad_write);
  expect(read_input(&input_fd, dest), bad_read);
  expect(Stdout_write(NULL, src), bad_write);
  assert(calls == 4);
  assert(write_all(3, base, len) == IO_BINDING && calls == 5);
  calls = 0;
  suffix = base;
  assert(write_all(3, base, len) == 0 && calls == 2);
  assert(munmap(base, len) == 0);

  calls = 0;
  uint8_t buf[257];
  expect(Entropy_fill(NULL, (Array){buf, 0}), (Result){0});
  expect(Entropy_fill(NULL, (Array){buf, sizeof buf}), RandomError_Range);
  assert(calls == 0);
  dest = (Array){buf, 4};
  reported = -1;
  errno = EPERM;
  expect(Entropy_fill(NULL, dest), RandomError_Denied);
  errno = ENOSYS;
  expect(Entropy_fill(NULL, dest), RandomError_Unsupported);
  reported = 4;
  expect(Entropy_fill(NULL, dest), (Result){0});
  reported = argc == 1 ? 3 : 5;
  expect(Entropy_fill(NULL, dest), RandomError_BindingError);
  expect(Entropy_fill(NULL, dest), RandomError_BindingError);
  assert(calls == 4);
}
