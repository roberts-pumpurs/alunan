#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <stdlib.h>
#include <string.h>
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

static int option(int fd, int level, int name, const void *value, socklen_t len) {
  if (level == IPPROTO_IPV6 && name == IPV6_V6ONLY && getenv("FAIL_V6ONLY")) {
    listener_fd = fd;
    errno = ENOPROTOOPT;
    return -1;
  }
  return setsockopt(fd, level, name, value, len);
}

// Check isolation before binding. Always use an unused loopback port
// even when testing a wildcard listener grant.
static int listen_here(int fd, const struct sockaddr *addr, socklen_t len) {
  listener_fd = fd;
  if (addr->sa_family == AF_INET6) {
    int only = 0;
    socklen_t size = sizeof only;
    if (len != sizeof(struct sockaddr_in6) ||
        getsockopt(fd, IPPROTO_IPV6, IPV6_V6ONLY, &only, &size) || !only)
      abort();
    struct sockaddr_in6 local = *(const struct sockaddr_in6 *)addr;
    local.sin6_addr = in6addr_loopback;
    local.sin6_port = 0;
    return bind(fd, (const struct sockaddr *)&local, len);
  }
  if (addr->sa_family != AF_INET || len != sizeof(struct sockaddr_in))
    abort();
  struct sockaddr_in local = *(const struct sockaddr_in *)addr;
  local.sin_port = 0;
  return bind(fd, (const struct sockaddr *)&local, len);
}

static int release_fd(int fd) {
  char tag = 'L';
  if (fd != listener_fd) {
    int i = 0;
    while (i < count && roots[i] != fd)
      i++;
    if (i == count) {
      // Only a temporary duplicate of the listener may close here.
      struct sockaddr_storage actual, bound;
      socklen_t a = sizeof actual, b = sizeof bound;
      if (getsockname(fd, (struct sockaddr *)&actual, &a) ||
          getsockname(listener_fd, (struct sockaddr *)&bound, &b) ||
          a != b || memcmp(&actual, &bound, a))
        abort();
      if (!getenv("FAIL_PROBE_CLOSE"))
        return close(fd);
      tag = 'P';
    } else {
      tag = '1' + i;
    }
  }
  if (write(STDOUT_FILENO, &tag, 1) != 1 || close(fd))
    abort();
  const char *fault = getenv("FAIL_RELEASE");
  if (tag == 'P' || (fault && *fault == tag)) {
    errno = EINTR;
    return -1;
  }
  return 0;
}
#define open acquire
#define bind listen_here
#define setsockopt option
#define close release_fd
