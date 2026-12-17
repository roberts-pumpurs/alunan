#include <spawn.h>
#include <sys/wait.h>
#ifdef __linux__
#include <dirent.h>
#endif

#ifdef ALU_RUN_CHILD
static char *child_path;
#endif
static int child_grant(void) {
#ifdef ALU_RUN_CHILD
  child_path = getenv("ALUNAN_SPAWN");
  if (!child_path || child_path[0] != '/')
    return 0;
#endif
#ifdef ALU_TOOL
  const char *tools = getenv("ALUNAN_TOOLS");
  if (!tools || strcmp(tools, "1"))
    return 0;
#endif
  // Automatic reaping would let the kernel reuse the PID before cancellation.
  struct sigaction action;
  sigset_t mask;
  return !sigaction(SIGCHLD, NULL, &action) && action.sa_handler == SIG_DFL &&
         !(action.sa_flags & SA_NOCLDWAIT) && !sigprocmask(SIG_SETMASK, NULL, &mask) &&
         !sigismember(&mask, SIGTERM) && !sigismember(&mask, SIGINT);
}

#if defined(__linux__) || defined(ALU_TOOL)
// Keep the writer out of the three slots replaced at launch, even when
// the parent started with closed standard streams.
static int child_pipe(int pair[2]) {
#ifdef __linux__
  if (pipe2(pair, O_CLOEXEC))
#else
  if (pipe(pair))
#endif
    return errno;
  if (pair[1] < 3) {
    int copy = fcntl(pair[1], F_DUPFD_CLOEXEC, 3);
    int error = errno;
    close(pair[1]);
    if (copy < 0) {
      close(pair[0]);
      return error;
    }
    pair[1] = copy;
  }
  return 0;
}
#endif

#ifdef __linux__
// Only the single-threaded child walks its own file table. This also
// covers inherited descriptors above a subsequently lowered open limit.
static int child_exec(char **argv, char **env, const int *writers) {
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
    if (dup2(fd && writers ? writers[fd - 1] : null, fd) < 0)
      return errno;
  if (null > 2 && close(null))
    return errno;
  sigset_t empty;
  if (sigemptyset(&empty) || sigprocmask(SIG_SETMASK, &empty, NULL) ||
      signal(SIGPIPE, SIG_DFL) == SIG_ERR)
    return errno;
  execve(argv[0], argv, env);
  return errno;
}
#else
static int start_child(pid_t *pid, char **argv, char **env, const int *writers) {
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
  for (int fd = 0; !error && fd < 3; fd++) {
    if (fd && writers)
      error = posix_spawn_file_actions_adddup2(&actions, writers[fd - 1], fd);
    else
      error = posix_spawn_file_actions_addopen(&actions, fd, "/dev/null",
                                               fd ? O_WRONLY : O_RDONLY, 0);
  }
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
  if (!error)
    error = posix_spawn(pid, argv[0], &actions, &attr, argv, env);
  posix_spawn_file_actions_destroy(&actions);
  posix_spawnattr_destroy(&attr);
  return error;
}

#endif

typedef struct {
  Array dest;
  size_t used;
  _Bool truncated;
} ChildStream;

typedef struct {
  int writers[2];
  struct pollfd readers[2];
  ChildStream streams[2];
} ChildCapture;

#ifdef ALU_TOOL
static void close_child_fd(int *fd) {
  if (*fd >= 0)
    close(*fd);
  *fd = -1;
}

static Result drain_child(ChildCapture *capture, _Bool exited) {
  struct pollfd *fds = capture->readers;
  while (fds[0].fd >= 0 || fds[1].fd >= 0) {
    if (!exited && atomic_load(&stopping))
      break;
    if (poll(fds, 2, 10) < 0) {
      if (errno == EINTR)
        continue;
      return ToolError_Capture(errno);
    }
    // One read per ready pipe keeps a busy writer from starving its peer
    // or delaying the next shutdown check.
    for (int i = 0; i < 2; i++) {
      // After exit wins a shutdown race, keep buffered bytes but never
      // wait for another process that inherited the write end.
      if (exited && fds[i].fd >= 0 && !(fds[i].revents & POLLHUP))
        return ChildError_Cancelled;
      if (!fds[i].revents)
        continue;
      uint8_t bytes[8192];
      ssize_t n = read(fds[i].fd, bytes, sizeof bytes);
      if (n < 0) {
        if (errno == EINTR || errno == EAGAIN)
          continue;
        return ToolError_Capture(errno);
      }
      if (!n) {
        close_child_fd(&fds[i].fd);
        continue;
      }
      ChildStream *stream = &capture->streams[i];
      size_t room = stream->dest.len - stream->used;
      size_t keep = (size_t)n;
      if (keep > room) {
        stream->truncated = 1;
        keep = room;
      }
      if (keep)
        memcpy(stream->dest.data + stream->used, bytes, keep);
      stream->used += keep;
    }
  }
  return (Result){0};
}
#endif

static int cancel_child(pid_t pid) {
  return kill(pid, SIGKILL) && errno != ESRCH ? errno : 0;
}
static Result wait_child(pid_t pid, ChildCapture *capture) {
  int status, error = 0;
  _Bool cancelled = 0;
  Result failure = {0};
#ifdef ALU_TOOL
  if (capture) {
    for (int i = 0; i < 2; i++)
      close_child_fd(&capture->writers[i]);
    failure = drain_child(capture, 0);
  }
#endif
  for (;;) {
    pid_t done = waitpid(pid, &status, cancelled ? 0 : WNOHANG);
    if (done == pid) {
      if (!WIFEXITED(status) && !WIFSIGNALED(status))
        continue;
      if (error)
        return ChildError_Signal(error);
      if (failure.error)
        return failure;
      if (cancelled && WIFSIGNALED(status) && WTERMSIG(status) == SIGKILL)
        return ChildError_Cancelled;
      if (WIFSIGNALED(status))
        return ChildError_Signalled(WTERMSIG(status));
      return (Result){.value = WEXITSTATUS(status)};
    }
    if (done < 0 && errno != EINTR)
      return ChildError_Wait(errno);
    if (!cancelled && (atomic_load(&stopping) || failure.error)) {
      cancelled = 1;
      error = cancel_child(pid);
#ifdef ALU_TOOL
      if (error && capture)
        for (int i = 0; i < 2; i++)
          close_child_fd(&capture->readers[i].fd);
#endif
    } else if (!done) {
      // Bound the lost wakeup if shutdown arrived just before the poll.
      poll(NULL, 0, 10);
    }
  }
}
static Result run_child(char **argv, char **env, ChildCapture *capture) {
  int *writers = capture ? capture->writers : NULL;
  if (atomic_load(&stopping))
    return ChildError_Cancelled;
#ifdef __linux__
  // An exec failure can look like exit 127 under translated Linux.
  // Report its errno over a private pipe that successful exec closes.
  int report[2];
  int setup = child_pipe(report);
  if (setup)
    return ChildError_Start(setup);
  pid_t pid = fork();
  if (!pid) {
    close(report[0]);
    int failure = child_exec(argv, env, writers);
    size_t sent = 0;
    while (sent < sizeof failure) {
      ssize_t n = write(report[1], (char *)&failure + sent, sizeof failure - sent);
      if (n < 0 && errno == EINTR)
        continue;
      if (n <= 0)
        break;
      sent += n;
    }
    _Exit(127);
  }
  int error = errno;
  close(report[1]);
  if (pid < 0) {
    close(report[0]);
    return ChildError_Start(error);
  }
  // One int fits atomically. Waiting first allows shutdown during exec.
  Result result = wait_child(pid, capture);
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
  int error = start_child(&pid, argv, env, writers);
  if (error)
    return ChildError_Start(error);
  return wait_child(pid, capture);
#endif
}

#ifdef ALU_RUN_CHILD
static Result Spawn_run(void *ctx) {
  char *argv[] = {child_path, NULL};
  char *env[] = {NULL};
  return run_child(argv, env, NULL);
}
#endif

#ifdef ALU_TOOL
enum { TOOL_ID = 64, TOOL_ENTRIES = 64, TOOL_BYTES = 16384 };

static _Bool tool_name_start(uint8_t c) {
  return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || c == '_';
}

static _Bool tool_digit(uint8_t c) { return c >= '0' && c <= '9'; }

static char *tool_grant(const char *prefix, Bytes tool) {
  char key[sizeof "ALUNAN_TOOL_" + TOOL_ID];
  size_t n = strlen(prefix);
  memcpy(key, prefix, n);
  memcpy(key + n, tool.data, tool.len);
  key[n + tool.len] = 0;
  return getenv(key);
}

static _Bool tool_all(const char *prefix, Bytes tool) {
  const char *grant = tool_grant(prefix, tool);
  return grant && !strcmp(grant, "all");
}

static _Bool tool_environment(char **entries, size_t count, char *entry) {
  if (!tool_name_start(entry[0]))
    return 0;
  size_t n = 1;
  while (tool_name_start(entry[n]) || tool_digit(entry[n]))
    n++;
  if (entry[n] != '=')
    return 0;
  for (size_t i = 0; i < count; i++)
    if (!strncmp(entries[i], entry, n + 1))
      return 0;
  return 1;
}

// Each two-byte length leaves room for the C terminator in the same budget.
static _Bool tool_entries(Bytes encoded, char **entries, char *storage, _Bool env) {
  size_t count = 0;
  while (encoded.len) {
    if (count == TOOL_ENTRIES || encoded.len < 2)
      return 0;
    size_t n = encoded.data[0] | (encoded.data[1] << 8);
    if (n > encoded.len - 2 || memchr(encoded.data + 2, 0, n))
      return 0;
    memcpy(storage, encoded.data + 2, n);
    storage[n] = 0;
    if (env && !tool_environment(entries, count, storage))
      return 0;
    entries[count++] = storage;
    storage += n + 1;
    encoded.data += n + 2;
    encoded.len -= n + 2;
  }
  entries[count] = NULL;
  return 1;
}

static ToolResult tool_failed(Result e) {
  if (e.error == ChildError_Cancelled.error) {
    Result child = ToolError_Child(e.value);
    return (ToolResult){.error = child.error, .variant = child.variant,
                        .cause = e.error, .cause_variant = e.variant, .value = e.value};
  }
  return (ToolResult){.error = e.error, .variant = e.variant, .value = e.value};
}

static ToolResult Spawn_capture(void *ctx, Bytes tool, Bytes args, Bytes env,
                                Array out, Array err) {
  if (atomic_load(&stopping))
    return tool_failed(ChildError_Cancelled);
  if (!tool.len || tool.len > TOOL_ID || args.len > TOOL_BYTES ||
      env.len > TOOL_BYTES - args.len)
    return tool_failed(ToolError_Invalid);
  for (size_t i = 0; i < tool.len; i++) {
    uint8_t c = tool.data[i];
    if (!tool_name_start(c) && !tool_digit(c) && c != '-')
      return tool_failed(ToolError_Invalid);
  }
  char storage[TOOL_BYTES], *argv[TOOL_ENTRIES + 2], *envp[TOOL_ENTRIES + 1];
  if (!tool_entries(args, argv + 1, storage, 0) ||
      !tool_entries(env, envp, storage + args.len, 1))
    return tool_failed(ToolError_Invalid);
  argv[0] = tool_grant("ALUNAN_TOOL_", tool);
  if (!argv[0] || argv[0][0] != '/' ||
      (args.len && !tool_all("ALUNAN_ARGV_", tool)) ||
      (env.len && !tool_all("ALUNAN_ENV_", tool)))
    return tool_failed(ToolError_Denied);

  ChildCapture capture = {.writers = {-1, -1},
                          .readers = {{.fd = -1}, {.fd = -1}},
                          .streams = {{.dest = out}, {.dest = err}}};
  Result result;
  for (int i = 0; i < 2; i++) {
    int pair[2];
    int error = child_pipe(pair);
    if (error) {
      result = ToolError_Capture(error);
      goto cleanup;
    }
    capture.readers[i] = (struct pollfd){.fd = pair[0], .events = POLLIN};
    capture.writers[i] = pair[1];
  }
  result = run_child(argv, envp, &capture);
  if (!result.error) {
    Result tail = drain_child(&capture, 1);
    if (tail.error)
      result = tail;
  }
cleanup:
  for (int i = 0; i < 2; i++) {
    close_child_fd(&capture.writers[i]);
    close_child_fd(&capture.readers[i].fd);
  }
  if (result.error)
    return tool_failed(result);
  ChildStream *streams = capture.streams;
  return (ToolResult){.record = {result.value, streams[0].used, streams[1].used,
                                streams[0].truncated, streams[1].truncated}};
}
#endif
