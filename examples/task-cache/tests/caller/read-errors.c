#define _GNU_SOURCE
#include <errno.h>
#include <stdlib.h>
#include <unistd.h>

static int record_fd = -1;
static size_t received;

static ssize_t short_read(int fd, void *dest, size_t count) {
  if (fd == STDIN_FILENO)
    return read(fd, dest, count);
  record_fd = fd;
  if (count > 102 - received)
    abort();
  if (received == 101 && getenv("FAIL_EOF")) {
    errno = EIO;
    return -1;
  }
  ssize_t n = read(fd, dest, count > 7 ? 7 : count);
  if (n > 0)
    received += n;
  return n;
}

static int checked_close(int fd) {
  int result = close(fd);
  if (fd == record_fd && getenv("FAIL_CLOSE")) {
    errno = EINTR;
    return -1;
  }
  return result;
}

#define read short_read
#define close checked_close
