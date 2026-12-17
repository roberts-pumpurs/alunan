#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int root_fd = -1, temp_fd = -1;

static int inject(const char *point) {
  return strstr(getenv("FAIL_PUBLISH"), point) != NULL;
}
static void record(char event) {
  assert(write(2, &event, 1) == 1);
}
static int reserve(int root, const char *path, int flags, mode_t mode) {
  assert((flags & (O_CREAT | O_EXCL)) == (O_CREAT | O_EXCL));
  assert(mode == 0600);
  root_fd = root;
  record('O');
  temp_fd = openat(root, path, flags, mode);
  return temp_fd;
}
static ssize_t transfer(int fd, const void *bytes, size_t size) {
  static int calls;
  assert(fd == temp_fd);
  record('W');
  if (++calls == 1) {
    errno = EINTR;
    return -1;
  }
  if (calls == 2 && size > 2)
    return write(fd, bytes, 2);
  if (inject("write")) {
    errno = ENOSPC;
    return -1;
  }
  if (inject("zero"))
    return 0;
  return write(fd, bytes, size);
}
static int sync_stage(int fd) {
  assert(fd == root_fd || fd == temp_fd);
  record(fd == root_fd ? 'D' : 'S');
  if (inject(fd == root_fd ? "dirsync" : "filesync")) {
    errno = EIO;
    return -1;
  }
  return fsync(fd);
}
static int release_fd(int fd) {
  assert(fd == root_fd || fd == temp_fd);
  record(fd == root_fd ? 'R' : 'C');
  assert(close(fd) == 0);
  if (inject(fd == root_fd ? "dirclose" : "fileclose")) {
    errno = EINTR;
    return -1;
  }
  return 0;
}
static int install(int root, const char *temp, int other, const char *dest) {
  assert(root == root_fd && other == root);
  record('P');
  if (inject("refuse")) {
    errno = EXDEV;
    return -1;
  }
  int result = renameat(root, temp, root, dest);
  if (inject("ambiguous")) {
    assert(!result);
    int reused = openat(root, temp, O_CREAT | O_EXCL | O_WRONLY, 0600);
    assert(reused >= 0 && write(reused, "other", 5) == 5 && !close(reused));
    errno = EIO;
    return -1;
  }
  return result;
}
static int remove_temp(int root, const char *temp, int flags) {
  assert(root == root_fd && !flags);
  record('U');
  if (inject("unlink")) {
    errno = EPERM;
    return -1;
  }
  return unlinkat(root, temp, flags);
}
#define openat reserve
#define write transfer
#define fsync sync_stage
#define close release_fd
#define renameat install
#define unlinkat remove_temp
