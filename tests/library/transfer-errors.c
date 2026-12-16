#define _GNU_SOURCE
#include <errno.h>
#include <string.h>
#include <sys/socket.h>
static ssize_t partial_read(int fd, void *p, size_t n, int flags) {
  static int calls;
  if (calls++ || n < 3)
    return 0;
  memcpy(p, "abc", 3);
  return 3;
}
static ssize_t partial_write(int fd, const void *p, size_t n, int flags) {
  static int calls;
  if (++calls == 1)
    return 2;
  if (calls > 2)
    return 0;
  errno = n == 3 && !memcmp(p, "cde", 3) ? EPIPE : EIO;
  return -1;
}
#define recv partial_read
#define send partial_write
