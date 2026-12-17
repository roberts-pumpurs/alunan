#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/shm.h>
#include <unistd.h>

static void *observe_attach(int id, const void *address, int flags) {
  assert(!address && flags == SHM_RDONLY);
  void *base = shmat(id, address, flags);
  assert(base != (void *)-1);
  assert(write(2, "a", 1) == 1);

  // Ask the kernel to store a byte without faulting the test process.
  int channel[2];
  assert(!pipe(channel));
  assert(write(channel[1], "x", 1) == 1);
  assert(read(channel[0], base, 1) == -1 && errno == EFAULT);
  assert(!close(channel[0]) && !close(channel[1]));
  return base;
}

static int observe_inspect(int id, int cmd, struct shmid_ds *info) {
  assert(cmd == IPC_STAT);
  if (getenv("FAIL_INSPECT"))
    return -1;
  assert(!shmctl(id, cmd, info));
  if (getenv("CANCEL_SHARED"))
    assert(!raise(SIGTERM));
  if (getenv("REMOVE_SHARED"))
    assert(!shmctl(id, IPC_RMID, NULL));
  return 0;
}

static int observe_detach(const void *base) {
  assert(!shmdt(base));
  assert(write(2, "d", 1) == 1);
  return getenv("FAIL_DETACH") ? -1 : 0;
}

#define shmat observe_attach
#define shmctl observe_inspect
#define shmdt observe_detach
