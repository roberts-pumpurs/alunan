#define _GNU_SOURCE
#include <assert.h>
#include <dirent.h>
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int fault(const char *name) {
  return strstr(getenv("FAIL_LIST"), name) != NULL;
}
static DIR *take_cursor(int fd) {
  if (fault("open")) {
    errno = ENOMEM;
    return NULL;
  }
  return fdopendir(fd);
}
static struct dirent *next_entry(DIR *cursor) {
  if (fault("read")) {
    errno = EIO;
    return NULL;
  }
  return readdir(cursor);
}
static int released(int result) {
  assert(!result);
  assert(write(2, "closed", 6) == 6);
  if (fault("close")) {
    errno = EINTR;
    return -1;
  }
  return 0;
}
#define fdopendir take_cursor
#define readdir next_entry
#define closedir(cursor) released(closedir(cursor))
#define close(fd) released(close(fd))
