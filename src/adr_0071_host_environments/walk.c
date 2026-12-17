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

static struct dirent *scan_entry(DIR *cursor) {
  errno = 0;
  return readdir(cursor);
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
    struct dirent *entry = scan_entry(cursor);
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

typedef struct TreeLevel {
  struct TreeLevel *parent;
  DIR *cursor;
  int fd;
  const char *name;
  size_t prefix;
} TreeLevel;

static Result push_tree(TreeLevel **top, int fd, const char *name, size_t prefix) {
  if (fd < 0)
    return atomic_load(&stopping) ? ListError_Read(ECANCELED) : ListError_Open(errno);
  TreeLevel *level = malloc(sizeof *level);
  DIR *cursor = level ? fdopendir(fd) : NULL;
  if (!cursor) {
    int error = level ? errno : ENOMEM;
    free(level);
    if (atomic_load(&stopping))
      return close(fd) ? ListError_ReadClose(ECANCELED) : ListError_Read(ECANCELED);
    return close(fd) ? ListError_OpenClose(error) : ListError_Open(error);
  }
  *level = (TreeLevel){*top, cursor, fd, name, prefix};
  *top = level;
  return atomic_load(&stopping) ? ListError_Read(ECANCELED) : (Result){0};
}

static Result pop_tree(TreeLevel **top, Result result) {
  TreeLevel *level = *top;
  *top = level->parent;
  result = end_walk(level->cursor, result);
  free(level);
  return result;
}

static Result finish_tree(TreeLevel **top, Result result) {
  while (*top)
    result = pop_tree(top, result);
  free(top);
  return result;
}

static Result FsInspect_beginTree(void *ctx) {
  if (atomic_load(&stopping))
    return ListError_Read(ECANCELED);
  TreeLevel **top = malloc(sizeof *top);
  if (!top)
    return ListError_Open(ENOMEM);
  int root = open(list_root, O_RDONLY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW);
  *top = NULL;
  Result result = push_tree(top, root, NULL, 0);
  if (result.error)
    return finish_tree(top, result);
  return (Result){.value = (uintptr_t)top};
}

static Result FsInspect_endTree(void *ctx, size_t cursor) {
  return finish_tree((TreeLevel **)cursor, (Result){0});
}

static Result FsInspect_nextTree(void *ctx, size_t cursor, Array dest) {
  TreeLevel **top = (TreeLevel **)cursor;
  while (*top) {
    if (atomic_load(&stopping))
      return finish_tree(top, ListError_Read(ECANCELED));
    TreeLevel *level = *top;
    struct dirent *entry = scan_entry(level->cursor);
    if (atomic_load(&stopping))
      return finish_tree(top, ListError_Read(ECANCELED));
    if (!entry) {
      if (errno)
        return finish_tree(top, ListError_Read(errno));
      Result result = pop_tree(top, (Result){0});
      if (result.error)
        return finish_tree(top, result);
      continue;
    }
    const char *name = entry->d_name;
    if (!strcmp(name, ".") || !strcmp(name, ".."))
      continue;
    size_t size = strlen(name);
    if (level->prefix >= dest.len || size >= dest.len - level->prefix)
      return finish_tree(top, ListError_Full);
    size_t count = 1 + level->prefix + size;

    struct stat status;
    uint8_t kind;
    int inspected = fstatat(level->fd, name, &status, AT_SYMLINK_NOFOLLOW);
    if (atomic_load(&stopping))
      return finish_tree(top, ListError_Read(ECANCELED));
    if (inspected) {
      if (errno != ENOENT)
        return finish_tree(top, ListError_Read(errno));
      kind = 4;
    } else if (S_ISDIR(status.st_mode)) {
      int child = descend(level->fd, name);
      if (child < 0 && errno == ENOENT) {
        kind = 4;
      } else {
        Result result = push_tree(top, child, name, count);
        if (result.error)
          return finish_tree(top, result);
        kind = 1;
      }
    } else {
      kind = S_ISREG(status.st_mode) ? 2 : S_ISLNK(status.st_mode) ? 3 : 5;
    }
    // Each name borrows its parked parent's dirent until that level pops.
    dest.data[0] = kind;
    memcpy(dest.data + 1 + level->prefix, name, size);
    for (; level->parent; level = level->parent) {
      size_t start = 1 + level->parent->prefix;
      memcpy(dest.data + start, level->name, level->prefix - start);
      dest.data[level->prefix] = '/';
    }
    return (Result){.value = count};
  }
  return finish_tree(top, (Result){0});
}
