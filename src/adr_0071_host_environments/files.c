#include <sys/stat.h>
#ifdef __linux__
#include <linux/openat2.h>
#include <sys/syscall.h>
#endif

// All grants name existing directories. Resolve at most one child
// directory and one regular file, always relative to an open descriptor.
static int directory_grant(const char *key) {
  const char *path = getenv(key);
  return path ? open(path, O_RDONLY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW)
              : -1;
}
static int open_regular(int root, Bytes name, int access) {
  if (!name.len || name.len >= PATH_MAX || memchr(name.data, 0, name.len))
    return -1;
  char path[PATH_MAX];
  memcpy(path, name.data, name.len);
  path[name.len] = 0;
  char *slash = strchr(path, '/');
  if (*path == '.' || slash == path ||
      (slash && (!slash[1] || slash[1] == '.' || strchr(slash + 1, '/'))))
    return -1;
  int flags = access | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW;
#ifdef __linux__
  // No fallback on kernels missing atomic mount and symlink checks.
  struct open_how how = {.flags = (unsigned)flags,
                         .resolve = RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS |
                                    RESOLVE_NO_XDEV};
  int fd = syscall(SYS_openat2, root, path, &how, sizeof how);
#else
  struct stat base;
  if (fstat(root, &base))
    return -1;
  int parent = root;
  if (slash) {
    *slash = 0;
    parent =
        openat(root, path, O_RDONLY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW);
    if (parent < 0)
      return -1;
    struct stat child;
    if (fstat(parent, &child) || child.st_dev != base.st_dev) {
      close(parent);
      return -1;
    }
  }
  int fd = openat(parent, slash ? slash + 1 : path, flags);
  if (parent != root)
    close(parent);
#endif
  if (fd < 0)
    return -1;
  struct stat status;
  if (fstat(fd, &status) || !S_ISREG(status.st_mode)
#ifndef __linux__
      || status.st_dev != base.st_dev
#endif
  ) {
    close(fd);
    return -1;
  }
  return fd;
}
static int close_regular(void *ctx) { return close((int)(intptr_t)ctx); }
static Result read_regular(void *ctx, Array dest) {
  int fd = (int)(intptr_t)ctx;
  return read_input(&fd, dest);
}
static int sync_regular(void *ctx) { return fsync((int)(intptr_t)ctx); }
static Result append_prefix(void *ctx, Bytes src) {
  ssize_t n;
  do
    n = write((int)(intptr_t)ctx, src.data, src.len);
  while (n < 0 && errno == EINTR);
  return n > 0 ? (Result){.value = (size_t)n}
               : (Result){.error = WRITE_ERROR, .value = n < 0 ? errno : EIO};
}
static Result append_regular(void *ctx, Bytes src) {
  int err = write_all((int)(intptr_t)ctx, src.data, src.len);
  return (Result){.error = err ? WRITE_ERROR : OK, .value = err};
}
static int grant_read(void *ctx, Bytes name, OwnedFile *file) {
  int fd = open_regular(*(int *)ctx, name, O_RDONLY);
  if (fd < 0)
    return -1;
  *file = (OwnedFile){.reader = {(void *)(intptr_t)fd, read_regular},
                      .close = close_regular};
  return 0;
}
static int grant_append(void *ctx, Bytes name, OwnedFile *file) {
  int fd = open_regular(*(int *)ctx, name, O_WRONLY | O_APPEND);
  if (fd < 0)
    return -1;
  *file = (OwnedFile){.writer = {(void *)(intptr_t)fd, append_regular,
                                 append_prefix, sync_regular},
                      .close = close_regular};
  return 0;
}
