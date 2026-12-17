#include <sys/stat.h>
#ifdef __linux__
#include <linux/openat2.h>
#include <sys/syscall.h>
#endif

// The launcher must control the tree and guarantee regular file leaves,
// stable mounts and reliable append placement for the entire grant.
static int directory_grant(const char *key) {
  const char *grant = getenv(key);
  if (!grant || strncmp(grant, "managed:", 8) || !grant[8])
    return -1;
#ifdef __APPLE__
#if defined(O_RESOLVE_BENEATH) && defined(O_NOFOLLOW_ANY)
  if (__builtin_available(macOS 27.0, *)) {
    // First reviewed deployment for this provider.
  } else {
    return -1;
  }
#else
  return -1;
#endif
#endif
  return open(grant + 8, O_RDONLY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW);
}

// Original single-file programs can declare only Denied and Failed.
// The module resolver supplies the full error families.
#ifdef OpenError_Denied
#define OPEN_FAILURE(cause) OpenError_##cause
#define CLOSE_FAILURE(cause) CloseError_##cause
#else
#define OPEN_FAILURE(cause) 1
#define CLOSE_FAILURE(cause) 1
#endif

static int lookup_error(int code) {
  switch (code) {
  case EACCES:
  case EPERM:
  case ELOOP:
  case EXDEV:
    return OPEN_FAILURE(Denied);
  case ENOENT:
    return OPEN_FAILURE(Missing);
  case ENOTDIR:
    return OPEN_FAILURE(NotDirectory);
  case ENAMETOOLONG:
    return OPEN_FAILURE(NameTooLong);
  case EISDIR:
    return OPEN_FAILURE(InvalidGrant);
  case EAGAIN:
    return OPEN_FAILURE(Retry);
  case EMFILE:
  case ENFILE:
    return OPEN_FAILURE(HandleLimit);
  case ENOSYS:
  case ENOTSUP:
    return OPEN_FAILURE(Unsupported);
  case EINVAL:
    return OPEN_FAILURE(BindingError);
  default:
    return OPEN_FAILURE(Io);
  }
}

static int open_regular(int root, Bytes name, int access, int *out) {
  if (name.len >= PATH_MAX)
    return OPEN_FAILURE(NameTooLong);
  if (!name.len || memchr(name.data, 0, name.len))
    return OPEN_FAILURE(Denied);
  char path[PATH_MAX];
  memcpy(path, name.data, name.len);
  path[name.len] = 0;
  const char *component = path;
  for (;;) {
    const char *slash = strchr(component, '/');
    if (!*component || slash == component)
      return OPEN_FAILURE(Denied);
    if (*component == '.' &&
        (access != O_RDONLY || component[1] == '/' || !component[1] ||
         (component[1] == '.' && (component[2] == '/' || !component[2]))))
      return OPEN_FAILURE(Denied);
    if (!slash)
      break;
    if (component != path && access != O_RDONLY)
      return OPEN_FAILURE(Denied);
    component = slash + 1;
  }
  int flags = access | O_NONBLOCK | O_CLOEXEC;
  int fd;
#ifdef __linux__
  struct open_how how = {.flags = (unsigned)flags,
                         .resolve = RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS |
                                    RESOLVE_NO_XDEV};
  fd = syscall(SYS_openat2, root, path, &how, sizeof how);
#elif defined(O_RESOLVE_BENEATH) && defined(O_NOFOLLOW_ANY)
  fd = openat(root, path, flags | O_RESOLVE_BENEATH | O_NOFOLLOW_ANY);
#else
  return OPEN_FAILURE(Unsupported);
#endif
  if (fd < 0)
    return lookup_error(errno);
  struct stat status;
  int mode = fcntl(fd, F_GETFL);
  if (mode < 0 || (mode & (O_ACCMODE | O_APPEND)) != access ||
      fstat(fd, &status) || !S_ISREG(status.st_mode)) {
    if (close(fd))
      return errno == EINTR ? OPEN_FAILURE(InvalidGrantCloseUncertain)
                            : OPEN_FAILURE(InvalidGrantCloseFailed);
    return OPEN_FAILURE(InvalidGrant);
  }
  *out = fd;
  return 0;
}
static int close_regular(void *ctx) {
  if (!close((int)(intptr_t)ctx))
    return 0;
  return errno == EINTR ? CLOSE_FAILURE(CloseUncertain) : CLOSE_FAILURE(Failed);
}
static Result read_regular(void *ctx, Array dest) {
  int fd = (int)(intptr_t)ctx;
  return read_input(&fd, dest);
}
static Result read_regular_at(void *ctx, size_t offset, Array dest) {
  _Static_assert(sizeof(off_t) == sizeof(int64_t) && (off_t)-1 < 0,
                 "expected signed 64-bit off_t");
  if (offset > INT64_MAX)
    return (Result){.error = OVERFLOW};
  if (!dest.len)
    return (Result){0};
  int fd = (int)(intptr_t)ctx;
  if (fd < 0)
    return (Result){.error = READ_ERROR, .value = EBADF};
  size_t request = io_request_size(dest.len);
  ssize_t n;
  do {
    n = pread(fd, dest.data, request, (off_t)offset);
  } while (n < 0 && errno == EINTR);
  if (n < 0)
    return (Result){.error = READ_ERROR, .value = errno};
  if ((size_t)n > request)
    return (Result){.error = READ_ERROR, .value = IO_BINDING};
  return (Result){.value = (size_t)n};
}
static int sync_regular(void *ctx) {
  if (!fsync((int)(intptr_t)ctx))
    return 0;
#ifdef SyncError_Failed
  switch (errno) {
  case ENOSPC:
    return SyncError_NoSpace;
  case EDQUOT:
    return SyncError_Quota;
  case EACCES:
  case EPERM:
    return SyncError_Denied;
  case EINTR:
    return SyncError_Interrupted;
  case ENOSYS:
  case EINVAL:
  case ENOTSUP:
#if EOPNOTSUPP != ENOTSUP
  case EOPNOTSUPP:
#endif
    return SyncError_Unsupported;
  case EBADF:
    return SyncError_BindingError;
  default:
    return SyncError_Io;
  }
#else
  return 1;
#endif
}
static Result append_prefix(void *ctx, Bytes src) {
  return write_prefix((int)(intptr_t)ctx, src);
}
static Result append_regular(void *ctx, Bytes src) {
  size_t err = write_all((int)(intptr_t)ctx, src.data, src.len);
  return (Result){.error = err ? WRITE_ERROR : OK, .value = err};
}
static int grant_read(void *ctx, Bytes name, OwnedFile *file) {
  int fd;
  int status = open_regular(*(int *)ctx, name, O_RDONLY, &fd);
  if (status)
    return status;
  *file = (OwnedFile){.reader = {(void *)(intptr_t)fd, ALU_FILE_READ},
                      .close = close_regular};
  return 0;
}
static int grant_append(void *ctx, Bytes name, OwnedFile *file) {
  int fd;
  int status = open_regular(*(int *)ctx, name, O_WRONLY | O_APPEND, &fd);
  if (status)
    return status;
  *file = (OwnedFile){.writer = {(void *)(intptr_t)fd, ALU_FILE_APPEND,
                                 ALU_FILE_PREFIX, ALU_FILE_SYNC},
                      .close = close_regular};
  return 0;
}
