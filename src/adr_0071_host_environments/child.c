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
#ifdef ALU_TOOL_PAIR
  const char *parallel = getenv("ALUNAN_PARALLEL_TOOLS");
  if (!parallel || strcmp(parallel, "1"))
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
  pid_t pid;
  int status;
#ifdef __linux__
  int report;
#endif
} Child;

static Result launch_child(Child *child, char **argv, char **env, int *writers) {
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
  child->report = report[0];
#else
  pid_t pid;
  int error = start_child(&pid, argv, env, writers);
  if (error)
    return ChildError_Start(error);
#endif
  child->pid = pid;
  return (Result){0};
}

static int cancel_child(pid_t pid) {
  return kill(pid, SIGKILL) && errno != ESRCH ? errno : 0;
}

// A positive PID belongs to this supervisor until the terminal wait.
// Never wait for or signal a process group or a descendant.
static Result wait_child(Child *child, _Bool cancelled) {
  int status;
  for (;;) {
    pid_t done = waitpid(child->pid, &status, cancelled ? 0 : WNOHANG);
    if (!done)
      return (Result){0};
    if (done < 0) {
      if (errno == EINTR)
        continue;
      int error = errno;
      child->pid = 0;
#ifdef __linux__
      close(child->report);
#endif
      return ChildError_Wait(error);
    }
    if (WIFEXITED(status) || WIFSIGNALED(status))
      break;
  }
  child->pid = 0;
#ifdef __linux__
  // Only the child held the writer. Its exit makes this read bounded.
  int error;
  ssize_t n;
  do {
    n = read(child->report, &error, sizeof error);
  } while (n < 0 && errno == EINTR);
  int cause = errno;
  close(child->report);
  if (n == sizeof error)
    return ChildError_Start(error);
  if (n)
    return ChildError_Wait(n < 0 ? cause : EIO);
#endif
  if (WIFSIGNALED(status)) {
    if (cancelled && WTERMSIG(status) == SIGKILL)
      return ChildError_Cancelled;
    return ChildError_Signalled(WTERMSIG(status));
  }
  child->status = WEXITSTATUS(status);
  return (Result){0};
}

typedef struct {
  Array dest;
  size_t used;
  _Bool truncated;
} ChildStream;

typedef struct {
  struct pollfd readers[4];
  ChildStream streams[4];
  int pipes;
} ChildCapture;

#ifdef ALU_TOOL
static void close_child_fd(int *fd) {
  if (*fd >= 0)
    close(*fd);
  *fd = -1;
}

static Result drain_ready(ChildCapture *capture, _Bool shutdown) {
  struct pollfd *fds = capture->readers;
  if (poll(fds, capture->pipes, 10) < 0)
    return errno == EINTR ? (Result){0} : ToolError_Capture(errno);
  // One read per ready pipe bounds the work before checking every PID.
  for (int i = 0; i < capture->pipes; i++) {
    if (fds[i].fd < 0)
      continue;
    // If exit won the shutdown race, keep buffered bytes but never wait
    // for a descendant that inherited the write end.
    if (shutdown && !(fds[i].revents & POLLHUP))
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
  return (Result){0};
}
#endif

static Result supervise(Child *children, int count, ChildCapture *capture, Result failure) {
  _Bool cancelled = 0;
  for (;;) {
    _Bool live = 0;
    for (int i = 0; i < count; i++) {
      if (!children[i].pid)
        continue;
      Result r = wait_child(&children[i], cancelled);
      if (!failure.error && r.error)
        failure = r;
      live |= children[i].pid != 0;
    }
    _Bool shutdown = atomic_load(&stopping);
    if (live && (shutdown || failure.error)) {
      // Signal all pending children before blocking on either wait.
      for (int i = 0; i < count; i++) {
        if (!children[i].pid)
          continue;
        int error = cancel_child(children[i].pid);
        if (error && !failure.error)
          failure = ChildError_Signal(error);
      }
#ifdef ALU_TOOL
      if (failure.error && capture)
        for (int i = 0; i < capture->pipes; i++)
          close_child_fd(&capture->readers[i].fd);
#endif
      cancelled = 1;
      continue;
    }
    if (failure.error)
      return failure;
#ifdef ALU_TOOL
    if (capture) {
      while (capture->pipes && capture->readers[capture->pipes - 1].fd < 0)
        capture->pipes--;
      if (capture->pipes) {
        failure = drain_ready(capture, shutdown);
        continue;
      }
    }
#endif
    if (!live)
      return (Result){0};
    poll(NULL, 0, 10);
  }
}

#ifdef ALU_RUN_CHILD
static Result Spawn_run(void *ctx) {
  char *argv[] = {child_path, NULL};
  char *env[] = {NULL};
  Child child = {0};
  Result r = launch_child(&child, argv, env, NULL);
  if (r.error)
    return r;
  r = supervise(&child, 1, NULL, r);
  return r.error ? r : (Result){.value = child.status};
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

typedef struct {
  char storage[TOOL_BYTES], *argv[TOOL_ENTRIES + 2], *envp[TOOL_ENTRIES + 1];
} ToolCommand;

static Result prepare_tool(ToolCommand *cmd, Bytes tool, Bytes args, Bytes env) {
  if (atomic_load(&stopping))
    return ChildError_Cancelled;
  if (!tool.len || tool.len > TOOL_ID || args.len > TOOL_BYTES ||
      env.len > TOOL_BYTES - args.len)
    return ToolError_Invalid;
  for (size_t i = 0; i < tool.len; i++) {
    uint8_t c = tool.data[i];
    if (!tool_name_start(c) && !tool_digit(c) && c != '-')
      return ToolError_Invalid;
  }
  if (!tool_entries(args, cmd->argv + 1, cmd->storage, 0) ||
      !tool_entries(env, cmd->envp, cmd->storage + args.len, 1))
    return ToolError_Invalid;
  cmd->argv[0] = tool_grant("ALUNAN_TOOL_", tool);
  if (!cmd->argv[0] || cmd->argv[0][0] != '/' ||
      (args.len && !tool_all("ALUNAN_ARGV_", tool)) ||
      (env.len && !tool_all("ALUNAN_ENV_", tool)))
    return ToolError_Denied;

  return (Result){0};
}

static Result capture_tools(ToolCommand *commands, Child *children, int count,
                            ChildCapture *capture) {
  Result result = {0};
  for (int i = 0; i < count; i++) {
    int writers[2] = {-1, -1};
    for (int j = 0; j < 2; j++) {
      int pair[2];
      int error = child_pipe(pair);
      if (error) {
        result = ToolError_Capture(error);
        break;
      }
      capture->readers[capture->pipes++] =
          (struct pollfd){.fd = pair[0], .events = POLLIN};
      writers[j] = pair[1];
    }
    if (!result.error)
      result = launch_child(&children[i], commands[i].argv, commands[i].envp, writers);
    close_child_fd(&writers[0]);
    close_child_fd(&writers[1]);
    if (result.error)
      break;
  }
  result = supervise(children, count, capture, result);
  for (int i = 0; i < capture->pipes; i++)
    close_child_fd(&capture->readers[i].fd);
  return result;
}

static ToolResult tool_output(Child child, ChildStream *streams) {
  return (ToolResult){.record = {child.status, streams[0].used, streams[1].used,
                                streams[0].truncated, streams[1].truncated}};
}

static ToolResult Spawn_capture(void *ctx, Bytes tool, Bytes args, Bytes env,
                                Array out, Array err) {
  ToolCommand command;
  Child child = {0};
  ChildCapture capture = {.streams = {{.dest = out}, {.dest = err}}};
  Result r = prepare_tool(&command, tool, args, env);
  if (!r.error)
    r = capture_tools(&command, &child, 1, &capture);
  return r.error ? tool_failed(r) : tool_output(child, capture.streams);
}

#ifdef ALU_TOOL_PAIR
static ToolPairResult Spawn_capturePair(void *ctx,
    Bytes tool1, Bytes args1, Bytes env1, Array out1, Array err1,
    Bytes tool2, Bytes args2, Bytes env2, Array out2, Array err2) {
  ToolCommand commands[2];
  Child children[2] = {0};
  ChildCapture capture = {.streams = {{.dest = out1}, {.dest = err1},
                                      {.dest = out2}, {.dest = err2}}};
  Result r = prepare_tool(&commands[0], tool1, args1, env1);
  if (!r.error)
    r = prepare_tool(&commands[1], tool2, args2, env2);
  if (!r.error)
    r = capture_tools(commands, children, 2, &capture);
  if (r.error) {
    ToolResult e = tool_failed(r);
    return (ToolPairResult){.error = e.error, .variant = e.variant, .cause = e.cause,
                            .cause_variant = e.cause_variant, .value = e.value};
  }
  ToolResult first = tool_output(children[0], capture.streams);
  ToolResult second = tool_output(children[1], capture.streams + 2);
  return (ToolPairResult){.record = {first.record, second.record}};
}
#endif
#endif
