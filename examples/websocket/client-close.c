#define _GNU_SOURCE
#define _DARWIN_C_SOURCE
#include <errno.h>
#include <stdlib.h>
#include <unistd.h>

// Consume the descriptor but report a close failure. Reject any retry.
static int interrupted_close(int fd) {
  static int attempted;
  if (attempted++ || close(fd))
    abort();
  errno = EINTR;
  return -1;
}
#define close interrupted_close
