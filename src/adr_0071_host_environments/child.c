#include <spawn.h>
#include <sys/wait.h>
#ifdef __linux__
#include <dirent.h>
#endif

static char *child_path;
static int child_grant(void) {
  child_path = getenv("ALUNAN_SPAWN");
  // Automatic reaping would let the kernel reuse the PID before cancellation.
  struct sigaction action;
  sigset_t mask;
  return child_path && child_path[0] == '/' &&
         !sigaction(SIGCHLD, NULL, &action) && action.sa_handler == SIG_DFL &&
         !(action.sa_flags & SA_NOCLDWAIT) && !sigprocmask(SIG_SETMASK, NULL, &mask) &&
         !sigismember(&mask, SIGTERM) && !sigismember(&mask, SIGINT);
}

#ifdef __linux__
// Only the single-threaded child walks its own file table. This also
// covers inherited descriptors above a subsequently lowered open limit.
static int child_exec(void) {
  DIR *dir = opendir("/proc/self/fd");
  if (!dir)
    return errno;
  int own = dirfd(dir);
  int error = own < 0 ? errno : 0;
  while (!error) {
    errno = 0;
    struct dirent *entry = readdir(dir);
    if (!entry) {
      error = errno;
      break;
    }
    if (entry->d_name[0] == '.')
      continue;
    char *end;
    long fd = strtol(entry->d_name, &end, 10);
    if (*end || fd < 0 || fd > INT_MAX)
      error = EINVAL;
    else if (fd > 2 && fd != own && fcntl((int)fd, F_SETFD, FD_CLOEXEC))
      error = errno;
  }
  if (closedir(dir) && !error)
    error = errno;
  if (error)
    return error;
  int null = open("/dev/null", O_RDWR);
  if (null < 0)
    return errno;
  for (int fd = 0; fd < 3; fd++)
    if (dup2(null, fd) < 0)
      return errno;
  if (null > 2 && close(null))
    return errno;
  sigset_t empty;
  if (sigemptyset(&empty) || sigprocmask(SIG_SETMASK, &empty, NULL) ||
      signal(SIGPIPE, SIG_DFL) == SIG_ERR)
    return errno;
  char *argv[] = {child_path, NULL};
  char *env[] = {NULL};
  execve(child_path, argv, env);
  return errno;
}
#else
static int start_child(pid_t *pid) {
  posix_spawnattr_t attr;
  int error = posix_spawnattr_init(&attr);
  if (error)
    return error;
  posix_spawn_file_actions_t actions;
  error = posix_spawn_file_actions_init(&actions);
  if (error) {
    posix_spawnattr_destroy(&attr);
    return error;
  }
  short flags = POSIX_SPAWN_SETSIGDEF | POSIX_SPAWN_SETSIGMASK;
  flags |= POSIX_SPAWN_CLOEXEC_DEFAULT;
  for (int fd = 0; !error && fd < 3; fd++)
    error = posix_spawn_file_actions_addopen(&actions, fd, "/dev/null",
                                             fd ? O_WRONLY : O_RDONLY, 0);
  sigset_t mask, defaults;
  if (!error && (sigemptyset(&mask) || sigemptyset(&defaults) ||
                 sigaddset(&defaults, SIGPIPE)))
    error = errno;
  if (!error)
    error = posix_spawnattr_setsigmask(&attr, &mask);
  if (!error)
    error = posix_spawnattr_setsigdefault(&attr, &defaults);
  if (!error)
    error = posix_spawnattr_setflags(&attr, flags);
  if (!error) {
    char *argv[] = {child_path, NULL};
    char *env[] = {NULL};
    error = posix_spawn(pid, child_path, &actions, &attr, argv, env);
  }
  posix_spawn_file_actions_destroy(&actions);
  posix_spawnattr_destroy(&attr);
  return error;
}

#endif

static int cancel_child(pid_t pid) {
  return kill(pid, SIGKILL) && errno != ESRCH ? errno : 0;
}
static Result wait_child(pid_t pid) {
  int status, error = 0;
  _Bool cancelled = 0;
  for (;;) {
    pid_t done = waitpid(pid, &status, cancelled ? 0 : WNOHANG);
    if (done == pid) {
      if (!WIFEXITED(status) && !WIFSIGNALED(status))
        continue;
      if (error)
        return ChildError_Signal(error);
      if (cancelled && WIFSIGNALED(status) && WTERMSIG(status) == SIGKILL)
        return ChildError_Cancelled;
      if (WIFSIGNALED(status))
        return ChildError_Signalled(WTERMSIG(status));
      return (Result){.value = WEXITSTATUS(status)};
    }
    if (done < 0 && errno != EINTR)
      return ChildError_Wait(errno);
    if (!cancelled && atomic_load(&stopping)) {
      cancelled = 1;
      error = cancel_child(pid);
    } else if (!done) {
      // Bound the lost wakeup if shutdown arrived just before the poll.
      poll(NULL, 0, 10);
    }
  }
}
static Result Spawn_run(void *ctx) {
  if (atomic_load(&stopping))
    return ChildError_Cancelled;
#ifdef __linux__
  // An exec failure can look like exit 127 under translated Linux.
  // Report its errno over a private pipe that successful exec closes.
  int report[2];
  if (pipe2(report, O_CLOEXEC))
    return ChildError_Start(errno);
  if (report[1] < 3) {
    int copy = fcntl(report[1], F_DUPFD_CLOEXEC, 3);
    int error = errno;
    close(report[1]);
    if (copy < 0) {
      close(report[0]);
      return ChildError_Start(error);
    }
    report[1] = copy;
  }
  pid_t pid = fork();
  if (!pid) {
    close(report[0]);
    int failure = child_exec();
    while (write(report[1], &failure, sizeof failure) < 0 && errno == EINTR) {}
    _Exit(127);
  }
  int error = errno;
  close(report[1]);
  if (pid < 0) {
    close(report[0]);
    return ChildError_Start(error);
  }
  // One int fits atomically. Waiting first allows shutdown during exec.
  Result result = wait_child(pid);
  ssize_t n;
  do {
    n = read(report[0], &error, sizeof error);
  } while (n < 0 && errno == EINTR);
  int cause = errno;
  close(report[0]);
  if (!n)
    return result;
  if (n != sizeof error)
    return ChildError_Wait(n < 0 ? cause : EIO);
  return ChildError_Start(error);
#else
  pid_t pid;
  int error = start_child(&pid);
  if (error)
    return ChildError_Start(error);
  return wait_child(pid);
#endif
}
