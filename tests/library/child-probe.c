#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

int main(int argc, char **argv) {
  if (argc != 1 || getenv("ALUNAN_SPAWN") || getenv("PRIVATE"))
    return 40;
  struct stat null, fd;
  if (stat("/dev/null", &null))
    return 41;
  for (int i = 0; i < 3; i++)
    if (fstat(i, &fd) || !S_ISCHR(fd.st_mode) || fd.st_rdev != null.st_rdev)
      return 42;
  if (fcntl(77, F_GETFD) != -1 || errno != EBADF)
    return 43;
  if (strstr(argv[0], "exit127"))
    return 127;
  if (strstr(argv[0], "signal-me"))
    raise(SIGKILL);
  if (strstr(argv[0], "cancel-me")) {
    alarm(10);
    FILE *ready = fopen("ready", "w");
    if (!ready)
      return 44;
    fprintf(ready, "%d\n", (int)getpid());
    fclose(ready);
    pause();
    return 45;
  }
  return 37;
}
