// A grant covers a stable local directory. Only this provider may mutate
// its reserved .alunan-tmp-* names until publication or cleanup completes.
static const char *publication_root;
static int publication_grant(void) {
  const char *create = getenv("ALUNAN_DIR_CREATE");
  const char *rename = getenv("ALUNAN_DIR_RENAME");
  const char *sync = getenv("ALUNAN_DIR_SYNC");
  if (!create || !rename || !sync || strcmp(create, rename) || strcmp(create, sync))
    return 0;
  publication_root = managed_root(create);
  return publication_root != NULL;
}

static int reserve_sibling(int root, char *temp) {
  for (char n = '0'; n <= '9'; ++n) {
    temp[sizeof ".alunan-tmp-" - 1] = n;
    int fd = openat(root, temp, O_WRONLY | O_CLOEXEC | O_CREAT | O_EXCL, 0600);
    if (fd >= 0 || errno != EEXIST)
      return fd;
  }
  return -1;
}

static int populate_sibling(int fd, Bytes data) {
  size_t sent = 0;
  while (sent < data.len) {
    size_t left = data.len - sent;
    size_t size = left > INT_MAX ? INT_MAX : left;
    ssize_t n = write(fd, data.data + sent, size);
    if (n < 0 && errno == EINTR)
      continue;
    if (n < 0)
      return errno;
    if (!n || (size_t)n > size)
      return EIO;
    sent += (size_t)n;
  }
  return 0;
}

static int sync_publication(int fd) { return fsync(fd); }
static int close_publication(int fd) { return close(fd); }
static int remove_sibling(int root, const char *temp) {
  return unlinkat(root, temp, 0);
}
static int publish_sibling(int root, const char *temp, const char *dest) {
  return renameat(root, temp, root, dest);
}

static WideResult FsOpenWrite_replace(void *ctx, Bytes name, Bytes data) {
  if (name.len > NAME_MAX)
    return PublishError_Destination(ENAMETOOLONG);
  if (!name.len || name.data[0] == '.' || memchr(name.data, '/', name.len) ||
      memchr(name.data, 0, name.len))
    return PublishError_Destination(EINVAL);
  char dest[NAME_MAX + 1], temp[] = ".alunan-tmp-0";
  memcpy(dest, name.data, name.len);
  dest[name.len] = 0;
  int root = open(publication_root, O_RDONLY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW);
  if (root < 0)
    return PublishError_Destination(errno);

  WideResult result = {0};
  unsigned failures = 0;
  int fd = reserve_sibling(root, temp);
  if (fd < 0) {
    result = PublishError_Create(errno);
  } else {
    int error = populate_sibling(fd, data);
    if (error)
      result = PublishError_Write(error);
    else if (sync_publication(fd))
      result = PublishError_Sync(errno);
    if (close_publication(fd)) {
      if (result.error)
        failures |= 1;
      else
        result = PublishError_Close(errno);
    }
    _Bool owned = 1;
    if (!result.error && publish_sibling(root, temp, dest)) {
      // An interrupted or indeterminate rename can leave the destination
      // published. Never unlink a name that may have been reused.
      if (errno == EIO || errno == EINTR) {
        owned = 0;
        result = PublishError_UnknownProgress(errno);
      } else
        result = PublishError_Rename(errno);
    }
    if (result.error) {
      if (owned && remove_sibling(root, temp))
        failures |= 2;
    } else if (sync_publication(root)) {
      result = PublishError_Published(errno);
    }
  }
  if (close_publication(root)) {
    if (!result.error)
      result = PublishError_PublishedClose(errno);
    else
      failures |= 4;
  }
  if (result.error) {
    static const unsigned cleanup[] = {
        PublishCleanup_Clean, PublishCleanup_File, PublishCleanup_Temporary,
        PublishCleanup_FileTemporary, PublishCleanup_Directory, PublishCleanup_FileDirectory,
        PublishCleanup_TemporaryDirectory, PublishCleanup_FileTemporaryDirectory};
    result.second = cleanup[failures];
  }
  return result;
}
