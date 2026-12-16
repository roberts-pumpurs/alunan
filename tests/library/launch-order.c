#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <stdlib.h>
#include <unistd.h>

static int roots[3], count, listener_fd = -1;
static int acquire(const char *path, int flags) {
  if (count == 3)
    abort();
  int fd = open(path, flags);
  if (fd >= 0)
    roots[count++] = fd;
  return fd;
}

// Ask the kernel for an unused loopback port. The command never accepts.
static int listen_here(int fd, const struct sockaddr *addr, socklen_t len) {
  struct sockaddr_in local = *(const struct sockaddr_in *)addr;
  local.sin_port = 0;
  listener_fd = fd;
  return bind(fd, (const struct sockaddr *)&local, len);
}

static int release_fd(int fd) {
  char tag = 'L';
  if (fd != listener_fd) {
    int i = 0;
    while (i < count && roots[i] != fd)
      i++;
    if (i == count)
      abort();
    tag = '1' + i;
  }
  if (write(STDOUT_FILENO, &tag, 1) != 1 || close(fd))
    abort();
  const char *fault = getenv("FAIL_RELEASE");
  if (fault && *fault == tag) {
    errno = EINTR;
    return -1;
  }
  return 0;
}
#define open acquire
#define bind listen_here
#define close release_fd
