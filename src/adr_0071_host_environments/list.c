#include <dirent.h>

static const char *list_root;
static int list_grant(void) {
  list_root = managed_root(getenv("ALUNAN_DIR_LIST"));
  return list_root != NULL;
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
