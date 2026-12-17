#include <sys/stat.h>

static int walk_grant(void) {
  const char *inspect = managed_root(getenv("ALUNAN_DIR_INSPECT"));
  const char *descend = managed_root(getenv("ALUNAN_DIR_DESCEND"));
  return inspect && descend && !strcmp(list_root, inspect) &&
         !strcmp(list_root, descend);
}

static int descend(int fd, const char *name) {
  return openat(fd, name, O_RDONLY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW);
}

// A child failure still consumes the parent cursor. If a release has
// already failed, retain the first error and the recorded close failure.
static Result end_walk(DIR *cursor, Result result) {
  if (!closedir(cursor))
    return result;
  int error = errno;
  if (!result.error)
    return ListError_Close(error);
  if (result.variant == ListError_Open(0).variant)
    return ListError_OpenClose(result.value);
  if (result.variant == ListError_Read(0).variant)
    return ListError_ReadClose(result.value);
  if (!result.variant && result.value == ListError_Full.value)
    return ListError_FullClose(error);
  return result;
}

// Only the root opens children. The parent cursor stays parked while
// a child uses its name, so readdir cannot overwrite that name.
static Result walk_level(int fd, const char *parent, Array dest, size_t used) {
  DIR *cursor = fdopendir(fd);
  if (!cursor) {
    int error = errno;
    return close(fd) ? ListError_OpenClose(error) : ListError_Open(error);
  }
  size_t prefix = parent ? strlen(parent) + 1 : 0;
  for (;;) {
    errno = 0;
    struct dirent *entry = readdir(cursor);
    if (!entry)
      return end_walk(cursor, errno ? ListError_Read(errno) : (Result){.value = used});
    const char *name = entry->d_name;
    if (!strcmp(name, ".") || !strcmp(name, ".."))
      continue;
    size_t size = strlen(name) + 1;
    if (prefix >= dest.len - used || size > dest.len - used - prefix - 1)
      return end_walk(cursor, ListError_Full);

    struct stat status;
    uint8_t kind;
    int child = -1;
    if (fstatat(fd, name, &status, AT_SYMLINK_NOFOLLOW)) {
      if (errno != ENOENT)
        return end_walk(cursor, ListError_Read(errno));
      kind = 4;
    } else if (S_ISDIR(status.st_mode)) {
      kind = 1;
      if (!parent && (child = descend(fd, name)) < 0) {
        if (errno != ENOENT)
          return end_walk(cursor, ListError_Open(errno));
        kind = 4;
      }
    } else {
      kind = S_ISREG(status.st_mode) ? 2 : S_ISLNK(status.st_mode) ? 3 : 5;
    }
    dest.data[used++] = kind;
    if (parent) {
      memcpy(dest.data + used, parent, prefix - 1);
      used += prefix;
      dest.data[used - 1] = '/';
    }
    memcpy(dest.data + used, name, size);
    used += size;
    if (child >= 0) {
      Result result = walk_level(child, name, dest, used);
      if (result.error)
        return end_walk(cursor, result);
      used = result.value;
    }
  }
}

static Result FsInspect_walk(void *ctx, Array dest) {
  int root = open(list_root, O_RDONLY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW);
  if (root < 0)
    return ListError_Open(errno);
  return walk_level(root, NULL, dest, 0);
}
