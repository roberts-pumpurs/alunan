#include <sys/stat.h>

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
  char *file = path;
  int parent = root;
  char *slash = strchr(path, '/');
  if (slash) {
    *slash = 0;
    file = slash + 1;
    if (!*path || *path == '.' || strchr(file, '/'))
      return -1;
    parent =
        openat(root, path, O_RDONLY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW);
    if (parent < 0)
      return -1;
  }
  int fd =
      !*file || *file == '.'
          ? -1
          : openat(parent, file, access | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW);
  if (parent != root)
    close(parent);
  if (fd < 0)
    return -1;
  struct stat status;
  if (fstat(fd, &status) || !S_ISREG(status.st_mode)) {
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
