#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static void emit(int fd, const char *data, size_t n) {
  while (n) {
    ssize_t sent = write(fd, data, n);
    if (sent < 0 && errno == EINTR)
      continue;
    if (sent <= 0)
      _Exit(50);
    data += sent;
    n -= sent;
  }
}

int main(int argc, char **argv, char **env) {
  alarm(10);
  struct stat null, fd;
  if (argv[0][0] != '/' || stat("/dev/null", &null) || fstat(0, &fd) ||
      !S_ISCHR(fd.st_mode) || fd.st_rdev != null.st_rdev)
    return 40;
  for (int i = 1; i < 3; i++)
    if (fstat(i, &fd) || !S_ISFIFO(fd.st_mode))
      return 41;
  for (int i = 3; i <= 77; i++) {
    if (fcntl(i, F_GETFD) == -1 && errno == EBADF)
      continue;
#if defined(__linux__) && defined(__x86_64__)
    // Rosetta opens the new image and its translator after exec.
    char link[32], path[PATH_MAX];
    snprintf(link, sizeof link, "/proc/self/fd/%d", i);
    ssize_t n = readlink(link, path, sizeof path - 1);
    if (i != 77 && n > 0) {
      path[n] = 0;
      if (!strcmp(path, argv[0]) || !strcmp(path, "/run/rosetta/rosetta"))
        continue;
    }
#endif
    return 42;
  }
  if (argc == 3 && !strcmp(argv[1], "two words") && !*argv[2]) {
    if (!env[0] || strcmp(env[0], "MARK=ok") || env[1])
      return 43;
    emit(1, "o", 1);
    emit(2, "e", 1);
    emit(1, "ut", 2);
    emit(2, "rr", 2);
    return 37;
  }
  if (argc == 65 && !env[0])
    return 64;
  if (argc == 1) {
    int count = 0;
    while (env[count])
      count++;
    return count;
  }
  if (argc == 2 && strlen(argv[1]) == 16373 && env[0] &&
      !strcmp(env[0], "MARK=ok") && !env[1])
    return 39;
  if (argc != 2 || env[0])
    return 44;
  if (!strcmp(argv[1], "127"))
    return 127;
  if (!strcmp(argv[1], "signal"))
    raise(SIGKILL);
  if (!strcmp(argv[1], "flood"))
    for (;;)
      emit(1, "busy", 4);
  int early = !strcmp(argv[1], "early");
  int late = !strcmp(argv[1], "late");
  if (early || late || !strcmp(argv[1], "large")) {
    char block[4096];
    for (int i = 0; i < 512; i++) {
      memset(block, late ? 'E' : 'e', sizeof block);
      emit(2, block, sizeof block);
      memset(block, late ? 'O' : 'o', sizeof block);
      emit(1, block, sizeof block);
    }
    emit(2, "!", 1);
    // Both children must finish writing before open can return. The
    // reader then waits for exit to close the writer, bounded by alarm.
    if (early || late) {
      int peer = open("peer", early ? O_WRONLY : O_RDONLY);
      if (peer < 0 || (late && read(peer, block, 1) != 0))
        return 46;
      if (early)
        return 127;
    }
    return 38;
  }
  return 45;
}
