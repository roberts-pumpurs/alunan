#define _GNU_SOURCE
#include <assert.h>
#include <spawn.h>
#include <sys/stat.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <errno.h>
#include <signal.h>
#include <unistd.h>

static enum { NORMAL, INTERRUPT, READ_ERROR_FAULT, STOP, EXIT_FIRST, BETWEEN } fault;
static pid_t reaped[2], cancelled[2];
static int launches, waits, kills, stop_signal, deny_kill;

static pid_t observe_wait(pid_t pid, int *status, int flags) {
  assert(pid > 0 && waits < 2);
  assert(!waits || reaped[0] != pid);
  pid_t r = waitpid(pid, status, flags);
  if (r == pid && (WIFEXITED(*status) || WIFSIGNALED(*status)))
    reaped[waits++] = pid;
  return r;
}

static int observe_kill(pid_t pid, int sig) {
  assert(pid > 0 && sig == SIGKILL && kills < 2);
  assert(!kills || cancelled[0] != pid);
  for (int i = 0; i < waits; i++)
    assert(reaped[i] != pid);
  cancelled[kills++] = pid;
  if (deny_kill) {
    errno = EPERM;
    return -1;
  }
  return kill(pid, sig);
}

static ssize_t observe_read(int fd, void *dest, size_t len) {
#ifdef __linux__
  // Fault the capture streams, never the exec report.
  if (len == sizeof(int))
    return read(fd, dest, len);
#endif
  if (fault == INTERRUPT || fault == READ_ERROR_FAULT) {
    errno = fault == INTERRUPT ? EINTR : EIO;
    fault = NORMAL;
    return -1;
  }
  if (fault == EXIT_FIRST) {
    siginfo_t info;
    assert(waits || !waitid(P_ALL, 0, &info, WEXITED | WNOWAIT));
    fault = NORMAL;
    assert(!raise(SIGTERM));
    return read(fd, dest, 1);
  }
  ssize_t n = read(fd, dest, len);
  if (fault == STOP && n > 0) {
    fault = NORMAL;
    assert(!raise(stop_signal));
  }
  return n;
}

static void launched(void) {
  launches++;
  if (fault == BETWEEN) {
    fault = NORMAL;
    assert(!raise(SIGTERM));
  }
}

#ifdef __linux__
static pid_t observe_fork(void) {
  pid_t pid = fork();
  if (pid > 0)
    launched();
  return pid;
}
#define fork observe_fork
#else
static int observe_spawn(pid_t *pid, const char *path,
                         const posix_spawn_file_actions_t *actions,
                         const posix_spawnattr_t *attr, char **argv, char **env) {
  int error = posix_spawn(pid, path, actions, attr, argv, env);
  if (!error)
    launched();
  return error;
}
#define posix_spawn observe_spawn
#endif

// Force short writes on the Linux exec failure pipe.
#define write(fd, data, len) write(fd, data, 1)
#define read observe_read
#define waitpid observe_wait
#define kill observe_kill
#define main tool_main
#include "tool.c"
#undef main
#undef kill
#undef waitpid
#undef read
#undef write
#undef fork
#undef posix_spawn

#define BYTES(s) ((Bytes){(const uint8_t *)(s), sizeof(s) - 1})
#define ID BYTES("a-B_9")
#define ARGS BYTES("\x09\0two words\0\0")
#define ENV BYTES("\x07\0MARK=ok")
#define EMPTY BYTES("")
enum { LARGE = 512 * 4096, LIMIT = 96 };
static uint8_t out[LARGE + 1], err[LARGE + 1];

static int before[LIMIT];

static void begin_capture(void) {
  for (int i = 0; i < LIMIT; i++)
    before[i] = fcntl(i, F_GETFD);
  launches = waits = kills = 0;
}

static void end_capture(void) {
  assert(launches == waits);
  for (int i = 0; i < LIMIT; i++)
    assert(before[i] == fcntl(i, F_GETFD));
  assert(waitpid(-1, NULL, 0) == -1 && errno == ECHILD);
}

static ToolResult capture(Bytes tool, Bytes args, Bytes env, size_t a, size_t b) {
  begin_capture();
  out[a] = err[b] = 0xff;
  ToolResult r = Spawn_capture(NULL, tool, args, env, (Array){out, a}, (Array){err, b});
  assert(out[a] == 0xff && err[b] == 0xff);
  end_capture();
  return r;
}

static int failed(ToolResult r, Result want) {
  if (want.error == ChildError_Cancelled.error)
    return r.error == ToolError_Invalid.error && r.variant == ToolError_Child(0).variant &&
           r.cause == want.error && r.cause_variant == want.variant && r.value == want.value;
  return r.error == want.error && r.variant == want.variant && r.value == want.value;
}

static void rejected(Bytes tool, Bytes args, Bytes env, Result want) {
  ToolResult r = capture(tool, args, env, 0, 0);
  assert(failed(r, want) && !waits && !kills);
}

static void exact(void) {
  ToolResult r = capture(ID, ARGS, ENV, 3, 3);
  assert(!r.error && r.record.f0 == 37 && waits == 1 && !kills);
  assert(r.record.f1 == 3 && !r.record.f3 && !memcmp(out, "out", 3));
  assert(r.record.f2 == 3 && !r.record.f4 && !memcmp(err, "err", 3));
}

static void limits(void) {
  uint8_t args[16385] = {0};
  uint8_t env[65 * 6];
  for (int i = 0; i < 65; i++) {
    uint8_t item[] = {4, 0, 'V', '0' + i / 10, '0' + i % 10, '='};
    memcpy(env + i * 6, item, 6);
  }
  ToolResult r = capture(ID, (Bytes){args, 128}, EMPTY, 0, 0);
  assert(!r.error && r.record.f0 == 64);
  rejected(ID, (Bytes){args, 130}, EMPTY, ToolError_Invalid);
  r = capture(ID, EMPTY, (Bytes){env, 384}, 0, 0);
  assert(!r.error && r.record.f0 == 64);
  rejected(ID, EMPTY, (Bytes){env, 390}, ToolError_Invalid);
  memset(args, 'x', sizeof args);
  size_t payload = 16384 - ENV.len - 2;
  args[0] = payload & 255;
  args[1] = payload >> 8;
  r = capture(ID, (Bytes){args, payload + 2}, ENV, 0, 0);
  assert(!r.error && r.record.f0 == 39);
  args[0]++;
  rejected(ID, (Bytes){args, payload + 3}, ENV, ToolError_Invalid);
  rejected(ID, (Bytes){args, sizeof args}, EMPTY, ToolError_Invalid);
  rejected((Bytes){args + 2, 64}, EMPTY, EMPTY, ToolError_Denied);
  rejected((Bytes){args + 2, 65}, EMPTY, EMPTY, ToolError_Invalid);
}

#define OTHER BYTES("PAIR")
#define FLOOD BYTES("\5\0flood")
#define SIGNAL BYTES("\6\0signal")
#define EARLY BYTES("\5\0early")
#define LATE BYTES("\4\0late")
static uint8_t out2[LARGE + 1], err2[LARGE + 1];

static ToolPairResult pair(Bytes first, Bytes tool, Bytes args, Bytes env,
                           size_t a, size_t b) {
  begin_capture();
  out[a] = err[a] = out2[b] = err2[b] = 0xff;
  ToolPairResult r = Spawn_capturePair(NULL,
      ID, first, EMPTY, (Array){out, a}, (Array){err, a},
      tool, args, env, (Array){out2, b}, (Array){err2, b});
  assert(out[a] == 0xff && err[a] == 0xff && out2[b] == 0xff && err2[b] == 0xff);
  end_capture();
  return r;
}

static int pair_failed(ToolPairResult r, Result want) {
  return failed((ToolResult){.error = r.error, .variant = r.variant,
                             .cause = r.cause, .cause_variant = r.cause_variant,
                             .value = r.value}, want);
}

static void reject_second(Bytes args, Bytes env, Result want) {
  ToolPairResult r = pair(FLOOD, OTHER, args, env, 0, 0);
  assert(pair_failed(r, want) && !launches && !kills);
}

static void pairs(const char *path) {
  assert(!unsetenv("ALUNAN_TOOL_PAIR") && !unsetenv("ALUNAN_ARGV_PAIR"));
  assert(!unsetenv("ALUNAN_ENV_PAIR"));
  reject_second(EMPTY, EMPTY, ToolError_Denied);
  assert(!setenv("ALUNAN_TOOL_PAIR", path, 1));
  reject_second(ARGS, EMPTY, ToolError_Denied);
  assert(!setenv("ALUNAN_ARGV_PAIR", "all", 1));
  reject_second(ARGS, ENV, ToolError_Denied);
  assert(!setenv("ALUNAN_ENV_PAIR", "all", 1));
  reject_second(BYTES("\1"), EMPTY, ToolError_Invalid);
  reject_second(ARGS, BYTES("\3\0X=1\3\0X=2"), ToolError_Invalid);

  ToolPairResult r = pair(BYTES("\3\0" "127"), OTHER, ARGS, ENV, 0, 3);
  assert(!r.error && waits == 2 && !kills);
  assert(r.record.f0.f0 == 127 && r.record.f1.f0 == 37);
  assert(!memcmp(out2, "out", 3) && !memcmp(err2, "err", 3));

  char dir[] = "/tmp/alunan-tools-XXXXXX";
  assert(mkdtemp(dir) && !chdir(dir) && !mkfifo("peer", 0600));
  for (int reverse = 0; reverse < 2; reverse++) {
    size_t b = reverse ? 2 : LARGE;
    r = pair(reverse ? LATE : EARLY, ID, reverse ? EARLY : LATE, EMPTY, LARGE, b);
    assert(!r.error && waits == 2 && !kills);
    assert(r.record.f0.f0 == (reverse ? 38 : 127));
    assert(r.record.f1.f0 == (reverse ? 127 : 38));
    assert(r.record.f0.f1 == LARGE && !r.record.f0.f3);
    assert(r.record.f0.f2 == LARGE && r.record.f0.f4);
    assert(r.record.f1.f1 == b && r.record.f1.f3 == reverse);
    assert(r.record.f1.f2 == b && r.record.f1.f4);
    for (size_t i = 0; i < LARGE; i++)
      assert(out[i] == (reverse ? 'O' : 'o') && err[i] == (reverse ? 'E' : 'e'));
    for (size_t i = 0; i < b; i++)
      assert(out2[i] == (reverse ? 'o' : 'O') && err2[i] == (reverse ? 'e' : 'E'));

    r = pair(reverse ? SIGNAL : FLOOD, ID, reverse ? FLOOD : SIGNAL, EMPTY, 0, 0);
    assert(pair_failed(r, ChildError_Signalled(SIGKILL)) && waits == 2 && kills == 1);
  }
  assert(!unlink("peer") && !chdir("/") && !rmdir(dir));

  assert(!setenv("ALUNAN_TOOL_PAIR", "/absent/alunan-tool", 1));
  r = pair(FLOOD, OTHER, EMPTY, EMPTY, 0, 0);
  assert(pair_failed(r, ChildError_Start(ENOENT)) && kills == 1);
#ifdef __linux__
  assert(waits == 2);
#else
  assert(waits == 1);
#endif

  fault = BETWEEN;
  r = pair(FLOOD, ID, FLOOD, EMPTY, 0, 0);
  assert(pair_failed(r, ChildError_Cancelled) && waits == 1 && kills == 1);
  reject_second(EMPTY, EMPTY, ChildError_Cancelled);
  atomic_store(&stopping, 0);

  fault = READ_ERROR_FAULT;
  r = pair(FLOOD, ID, FLOOD, EMPTY, 0, 0);
  assert(pair_failed(r, ToolError_Capture(EIO)) && kills == 2 && waits == 2);
  fault = STOP;
  stop_signal = SIGINT;
  r = pair(FLOOD, ID, FLOOD, EMPTY, 0, 0);
  assert(pair_failed(r, ChildError_Cancelled) && kills == 2 && waits == 2);
  atomic_store(&stopping, 0);
}

int main(int argc, char **argv) {
  alarm(20);
  char path[PATH_MAX];
  assert(argc == 2 && realpath(argv[1], path));
  struct rlimit limit = {LIMIT, LIMIT};
  assert(!setrlimit(RLIMIT_NOFILE, &limit));
  assert(dup2(0, 77) == 77);
  assert(!setenv("PRIVATE", "parent", 1));
  assert(!unsetenv("ALUNAN_SPAWN") && !unsetenv("ALUNAN_TOOLS"));
  assert(!unsetenv("ALUNAN_TOOL_a-B_9") && !unsetenv("ALUNAN_ARGV_a-B_9"));
  assert(!unsetenv("ALUNAN_ENV_a-B_9"));
  assert(!child_grant());
  assert(!setenv("ALUNAN_TOOLS", "all", 1) && !child_grant());
  assert(!setenv("ALUNAN_TOOLS", "1", 1));
  assert(!unsetenv("ALUNAN_PARALLEL_TOOLS") && !child_grant());
  assert(!setenv("ALUNAN_PARALLEL_TOOLS", "all", 1) && !child_grant());
  assert(!setenv("ALUNAN_PARALLEL_TOOLS", "1", 1));
  assert(!unsetenv("ALUNAN_TOOLS") && !child_grant());
  assert(!setenv("ALUNAN_TOOLS", "1", 1));
  assert(signal(SIGCHLD, SIG_IGN) == SIG_DFL && !child_grant());
  assert(signal(SIGCHLD, SIG_DFL) == SIG_IGN);
  assert(prepare_host());
  rejected(EMPTY, EMPTY, EMPTY, ToolError_Invalid);
  rejected(BYTES("bad.name"), EMPTY, EMPTY, ToolError_Invalid);
  rejected(BYTES("a\0b"), EMPTY, EMPTY, ToolError_Invalid);
  rejected(ID, EMPTY, EMPTY, ToolError_Denied);
  assert(!setenv("ALUNAN_TOOL_a-B_9", "relative", 1));
  rejected(ID, EMPTY, EMPTY, ToolError_Denied);
  assert(!setenv("ALUNAN_TOOL_a-B_9", "/absent/alunan-tool", 1));
  ToolResult r = capture(ID, EMPTY, EMPTY, 0, 0);
  assert(failed(r, ChildError_Start(ENOENT)));
#ifdef __linux__
  assert(waits == 1);
#else
  assert(!waits);
#endif
  assert(!setenv("ALUNAN_TOOL_a-B_9", path, 1));
  rejected(BYTES("a-B_"), EMPTY, EMPTY, ToolError_Denied);
  r = capture(ID, EMPTY, EMPTY, 0, 0);
  assert(!r.error && !r.record.f0 && !r.record.f3 && !r.record.f4);
  rejected(ID, ARGS, EMPTY, ToolError_Denied);
  rejected(ID, BYTES("\0\0"), EMPTY, ToolError_Denied);
  assert(!setenv("ALUNAN_ARGV_a-B_9", "all ", 1));
  rejected(ID, ARGS, EMPTY, ToolError_Denied);
  assert(!setenv("ALUNAN_ARGV_a-B_9", "all", 1));
  rejected(ID, ARGS, ENV, ToolError_Denied);
  assert(!setenv("ALUNAN_ENV_a-B_9", "ALL", 1));
  rejected(ID, ARGS, ENV, ToolError_Denied);
  assert(!setenv("ALUNAN_ENV_a-B_9", "all", 1));
  rejected(ID, BYTES("\1"), EMPTY, ToolError_Invalid);
  rejected(ID, BYTES("\2\0x"), EMPTY, ToolError_Invalid);
  rejected(ID, BYTES("\3\0x\0y"), EMPTY, ToolError_Invalid);
  rejected(ID, ARGS, BYTES("\3\0A=\0"), ToolError_Invalid);
  rejected(ID, ARGS, BYTES("\2\0=x"), ToolError_Invalid);
  rejected(ID, ARGS, BYTES("\2\0AB"), ToolError_Invalid);
  rejected(ID, ARGS, BYTES("\2\0" "1="), ToolError_Invalid);
  rejected(ID, ARGS, BYTES("\4\0A-B="), ToolError_Invalid);
  rejected(ID, ARGS, BYTES("\3\0X=1\3\0X=2"), ToolError_Invalid);
  limits();
  pairs(path);
  fault = INTERRUPT;
  exact();
  assert(fault == NORMAL);
  r = capture(ID, ARGS, ENV, 0, 2);
  assert(!r.error && r.record.f0 == 37 && !r.record.f1 && r.record.f3);
  assert(r.record.f2 == 2 && r.record.f4 && !memcmp(err, "er", 2));
  r = capture(ID, BYTES("\3\0" "127"), EMPTY, 0, 0);
  assert(!r.error && r.record.f0 == 127 && waits == 1);
  r = capture(ID, BYTES("\6\0signal"), EMPTY, 0, 0);
  assert(failed(r, ChildError_Signalled(SIGKILL)) && waits == 1);
  r = capture(ID, BYTES("\5\0large"), EMPTY, LARGE, LARGE);
  assert(!r.error && r.record.f0 == 38 && waits == 1);
  assert(r.record.f1 == LARGE && !r.record.f3);
  assert(r.record.f2 == LARGE && r.record.f4);
  for (int i = 0; i < LARGE; i++)
    assert(out[i] == 'o' && err[i] == 'e');

  r = capture(ID, BYTES("\5\0large"), EMPTY, 2, 1);
  assert(!r.error && r.record.f0 == 38 && waits == 1);
  assert(r.record.f1 == 2 && r.record.f3 && !memcmp(out, "oo", 2));
  assert(r.record.f2 == 1 && r.record.f4 && err[0] == 'e');

  int slots[LIMIT], count = 0;
  while ((slots[count] = dup(0)) >= 0)
    count++;
  assert(errno == EMFILE && count > 6);
  for (int i = 0; i < 3; i++)
    close(slots[--count]);
  rejected(ID, ARGS, ENV, ToolError_Capture(EMFILE));
  // Leave three slots after the first launch, one short of two pipes.
  close(slots[--count]);
  close(slots[--count]);
#ifdef __linux__
  close(slots[--count]); // The first child's exec report occupies one slot.
#endif
  ToolPairResult partial = pair(FLOOD, ID, FLOOD, EMPTY, 0, 0);
  assert(pair_failed(partial, ToolError_Capture(EMFILE)) && waits == 1 && kills == 1);
  while (count)
    close(slots[--count]);

  fault = READ_ERROR_FAULT;
  r = capture(ID, BYTES("\5\0flood"), EMPTY, 3, 0);
  assert(failed(r, ToolError_Capture(EIO)) && kills == 1 && waits == 1);
  for (int i = 0; i < 2; i++) {
    stop_signal = i ? SIGINT : SIGTERM;
    fault = STOP;
    r = capture(ID, BYTES("\5\0flood"), EMPTY, 0, 0);
    assert(failed(r, ChildError_Cancelled) && kills == 1 && waits == 1);
    rejected(ID, ARGS, ENV, ChildError_Cancelled);
    atomic_store(&stopping, 0);
  }
  deny_kill = 1;
  fault = STOP;
  r = capture(ID, BYTES("\5\0flood"), EMPTY, 0, 0);
  assert(failed(r, ChildError_Signal(EPERM)) && kills == 1 && waits == 1);
  deny_kill = 0;
  atomic_store(&stopping, 0);
  fault = EXIT_FIRST;
  exact();
  assert(atomic_load(&stopping));
  atomic_store(&stopping, 0);
  close(0);
  close(1);
  close(2);
  exact();
}
