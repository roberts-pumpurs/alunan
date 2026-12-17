#include <dirent.h>

// The launcher controls this path and its ancestors throughout the grant.
static const char *list_root;
static int list_grant(void) {
  const char *grant = getenv("ALUNAN_DIR_LIST");
  if (!grant || strncmp(grant, "managed:/", 9))
    return 0;
  list_root = grant + 8;
  return !list_root[1] || list_root[strlen(list_root) - 1] != '/';
}

static Result FsList_entries(void *ctx, Array dest) {
  int fd = open(list_root, O_RDONLY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW);
  if (fd < 0)
    return ListError_Open(errno);
  DIR *cursor = fdopendir(fd);
  if (!cursor) {
    int error = errno;
    return close(fd) ? ListError_OpenClose(error) : ListError_Open(error);
  }
  size_t used = 0;
  for (;;) {
    errno = 0;
    struct dirent *entry = readdir(cursor);
    if (!entry) {
      int error = errno;
      int failed = closedir(cursor);
      if (error)
        return failed ? ListError_ReadClose(error) : ListError_Read(error);
      if (failed)
        return ListError_Close(errno);
      return (Result){.value = used};
    }
    const char *name = entry->d_name;
    if (!strcmp(name, ".") || !strcmp(name, ".."))
      continue;
    size_t size = strlen(name) + 1;
    if (size > dest.len - used)
      return closedir(cursor) ? ListError_FullClose(errno) : ListError_Full;
    memcpy(dest.data + used, name, size);
    used += size;
  }
}
