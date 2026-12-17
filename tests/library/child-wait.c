#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <sys/wait.h>
#include <unistd.h>

// Interrupt the first observation. Count terminal waits, including any
// attempt to wait a second time after the PID has been released.
static pid_t observe_child(pid_t pid, int *status, int flags) {
  static int interrupted, reaped;
  assert(pid > 0 && !reaped);
  if (!interrupted++) {
    errno = EINTR;
    return -1;
  }
  pid_t r = waitpid(pid, status, flags);
  if (r == pid && (WIFEXITED(*status) || WIFSIGNALED(*status))) {
    reaped = 1;
    assert(write(2, "reaped", 6) == 6);
  }
  return r;
}
#define waitpid observe_child
