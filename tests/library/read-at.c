#define _GNU_SOURCE
#include <errno.h>
#include <stdlib.h>
#include <unistd.h>

static int file_fd = -1;
static int closes;

static void check_close(void) {
  if (closes != 1)
    abort();
}

static ssize_t injected_pread(int fd, void *dest, size_t count, off_t offset) {
  if (offset != 3 || count != 8)
    abort();
  if (file_fd == -1) {
    if (atexit(check_close))
      abort();
    file_fd = fd;
    errno = EINTR;
    return -1;
  }
  if (fd != file_fd)
    abort();
  if (getenv("OVERSIZE_READ"))
    return count + 1;
  errno = ECANCELED;
  return -1;
}

static int count_close(int fd) {
  if (fd == file_fd)
    ++closes;
  return close(fd);
}

#define pread injected_pread
#define close count_close
