#define _GNU_SOURCE
#include <assert.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int fault(const char *name) {
  return strstr(getenv("FAIL_WALK"), name) != NULL;
}
static int child_fd = -1;
static int inspect_name(int fd, const char *name, struct stat *info, int flags) {
  assert(flags & AT_SYMLINK_NOFOLLOW);
  if (!strcmp(name, "deleted"))
    assert(unlinkat(fd, name, 0) == 0);
  if (fd == child_fd && fault("inspect")) {
    errno = EIO;
    return -1;
  }
  return fstatat(fd, name, info, flags);
}
static int open_child(int fd, const char *name, int flags) {
  assert((flags & (O_DIRECTORY | O_NOFOLLOW)) == (O_DIRECTORY | O_NOFOLLOW));
  if (fault("swap") || fault("vanish")) {
    assert(!unlinkat(fd, name, AT_REMOVEDIR));
    if (fault("swap"))
      assert(!symlinkat("..", fd, name));
  }
  child_fd = openat(fd, name, flags);
  return child_fd;
}
static DIR *take_cursor(int fd) {
  if (fd == child_fd && fault("cursor")) {
    errno = ENOMEM;
    return NULL;
  }
  return fdopendir(fd);
}
static int released(int fd, int result) {
  assert(!result);
  assert(write(2, fd == child_fd ? "c" : "r", 1) == 1);
  if (fault("close")) {
    errno = EINTR;
    return -1;
  }
  return 0;
}
static int release_cursor(DIR *cursor) {
  int fd = dirfd(cursor);
  return released(fd, closedir(cursor));
}
#define fstatat inspect_name
#define openat open_child
#define fdopendir take_cursor
#define closedir release_cursor
#define close(fd) released(fd, close(fd))
