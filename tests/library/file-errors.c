#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#ifdef __linux__
// Some emulators lack openat2. Only the fault fixture can take a
// pre-opened log from the shell after testing the real lookup.
#define syscall(number, ...) (getenv("PREOPENED_LOG") ? dup(3) : syscall(number, __VA_ARGS__))
#endif

static int attempts, live;
static void *allocate_block(size_t n) {
  if (++attempts == 2 && getenv("FAIL_GROWTH"))
    return NULL;
  void *p = malloc(n);
  if (p)
    ++live;
  return p;
}
static void release_block(void *p) {
  if (--live < 0)
    abort();
  free(p);
}

static int replacement = -1;
static void check_replacement(void) {
  if (live || replacement < 0 || close(replacement))
    abort();
}

// Release the file and give the number to another owner before reporting
// EINTR. A second attempt would close that owner's descriptor.
static int interrupted_close(int fd) {
  if (fd == replacement)
    abort();
  if (replacement >= 0 || getenv("CLEAN_CLOSE"))
    return close(fd);
  if (getenv("FAIL_GROWTH") && (live || attempts != 2))
    abort();
  if (close(fd))
    abort();
  replacement = open(".", O_RDONLY | O_DIRECTORY);
  if (fd != replacement || atexit(check_replacement))
    abort();
  errno = EINTR;
  return -1;
}

static int injected_sync(int fd) {
  static int calls;
  if (++calls != 1 || getenv("FAIL_WRITE"))
    abort();
  const char *fault = getenv("FAIL_SYNC");
  if (!fault)
    return fsync(fd);
  #define INJECT(code) if (!strcmp(fault, #code)) { errno = code; return -1; }
  INJECT(ENOSPC)
  INJECT(EDQUOT)
  INJECT(EACCES)
  INJECT(EPERM)
  INJECT(EINTR)
  INJECT(ENOTSUP)
  INJECT(EOPNOTSUPP)
  INJECT(EINVAL)
  INJECT(ENOSYS)
  INJECT(EBADF)
  INJECT(EIO)
  #undef INJECT
  abort();
}

static ssize_t injected_write(int fd, const void *p, size_t n) {
  if (!getenv("FAIL_WRITE"))
    return write(fd, p, n);
  errno = ENOSPC;
  return -1;
}
static int checked_flags(int fd, int command) {
  if (command == F_GETFD && fd == STDOUT_FILENO)
    return fcntl(fd, command);
  if (command != F_GETFL)
    abort();
  int flags = fcntl(fd, command);
  return getenv("LOSE_APPEND") ? flags & ~O_APPEND : flags;
}
#define malloc allocate_block
#define free release_block
#define fcntl checked_flags
#define close interrupted_close
#define fsync injected_sync
#define write injected_write
