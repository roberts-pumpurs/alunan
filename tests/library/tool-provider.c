#define _GNU_SOURCE
#include <assert.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include "../../src/adr_0039_native_backend/runtime.c"
#include "../../src/adr_0071_host_environments/native.c"

#define ALU_CHILD
#define ALU_TOOL
#define ChildError_Start(n) ((Result){.error = 1, .value = (n)})
#define ChildError_Signalled(n) ((Result){.error = 2, .value = (n)})
#define ChildError_Cancelled ((Result){.error = 3})
#define ChildError_Wait(n) ((Result){.error = 4, .value = (n)})
#define ChildError_Signal(n) ((Result){.error = 5, .value = (n)})
#define ChildError_Denied ((Result){.error = 6})
#define ChildError_Invalid ((Result){.error = 7})
#define ChildError_Capture(n) ((Result){.error = 8, .value = (n)})
typedef struct {
  RESULT_HEADER;
  union {
    uint64_t value;
    struct {
      size_t status, outLen, errLen;
      _Bool outTruncated, errTruncated;
    } record;
  };
} ToolResult;

static ToolResult Tool_failed(Result error) {
  return (ToolResult){.error = error.error, .value = error.value};
}

static enum { NORMAL, INTERRUPT, READ_ERROR_FAULT, STOP, EXIT_FIRST } fault;
static int waits, kills, stop_signal, deny_kill;

static pid_t observe_wait(pid_t pid, int *status, int flags) {
  assert(pid > 0 && !waits);
  pid_t r = waitpid(pid, status, flags);
  if (r == pid && (WIFEXITED(*status) || WIFSIGNALED(*status)))
    waits++;
  return r;
}

static int observe_kill(pid_t pid, int sig) {
  assert(pid > 0 && !waits && sig == SIGKILL && !kills);
  kills++;
  if (deny_kill) {
    errno = EPERM;
    return -1;
  }
  return kill(pid, sig);
}

static ssize_t observe_read(int fd, void *dest, size_t len) {
  if (fault == INTERRUPT || fault == READ_ERROR_FAULT) {
    errno = fault == INTERRUPT ? EINTR : EIO;
    fault = NORMAL;
    return -1;
  }
  if (fault == EXIT_FIRST) {
    siginfo_t info;
    assert(!waitid(P_ALL, 0, &info, WEXITED | WNOWAIT));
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

// Force short writes on the Linux exec failure pipe.
#define write(fd, data, len) write(fd, data, 1)
#define read observe_read
#define waitpid observe_wait
#define kill observe_kill
#include "../../src/adr_0071_host_environments/child.c"
#undef kill
#undef waitpid
#undef read
#undef write
#include "../../src/adr_0071_host_environments/launch.c"

#define BYTES(s) ((Bytes){(const uint8_t *)(s), sizeof(s) - 1})
#define ID BYTES("a-B_9")
#define ARGS BYTES("\x09\0two words\0\0")
#define ENV BYTES("\x07\0MARK=ok")
#define EMPTY BYTES("")
enum { LARGE = 512 * 4096, LIMIT = 96 };
static uint8_t out[LARGE + 1], err[LARGE + 1];

static ToolResult capture(Bytes tool, Bytes args, Bytes env, size_t a, size_t b) {
  int before[LIMIT];
  for (int i = 0; i < LIMIT; i++)
    before[i] = fcntl(i, F_GETFD);
  waits = kills = 0;
  out[a] = err[b] = 0xff;
  ToolResult r = Spawn_capture(NULL, tool, args, env, (Array){out, a}, (Array){err, b});
  assert(out[a] == 0xff && err[b] == 0xff);
  for (int i = 0; i < LIMIT; i++)
    assert(before[i] == fcntl(i, F_GETFD));
  pid_t live = waitpid(-1, NULL, 0);
  assert(live == -1 && errno == ECHILD);
  return r;
}

static void rejected(Bytes tool, Bytes args, Bytes env, Result want) {
  ToolResult r = capture(tool, args, env, 0, 0);
  assert(r.error == want.error && r.value == want.value && !waits && !kills);
}

static void exact(void) {
  ToolResult r = capture(ID, ARGS, ENV, 3, 3);
  assert(!r.error && r.record.status == 37 && waits == 1 && !kills);
  assert(r.record.outLen == 3 && !r.record.outTruncated && !memcmp(out, "out", 3));
  assert(r.record.errLen == 3 && !r.record.errTruncated && !memcmp(err, "err", 3));
}

static void limits(void) {
  uint8_t args[16385] = {0};
  uint8_t env[65 * 6];
  for (int i = 0; i < 65; i++) {
    uint8_t item[] = {4, 0, 'V', '0' + i / 10, '0' + i % 10, '='};
    memcpy(env + i * 6, item, 6);
  }
  ToolResult r = capture(ID, (Bytes){args, 128}, EMPTY, 0, 0);
  assert(!r.error && r.record.status == 64);
  rejected(ID, (Bytes){args, 130}, EMPTY, ChildError_Invalid);
  r = capture(ID, EMPTY, (Bytes){env, 384}, 0, 0);
  assert(!r.error && r.record.status == 64);
  rejected(ID, EMPTY, (Bytes){env, 390}, ChildError_Invalid);
  memset(args, 'x', sizeof args);
  size_t payload = 16384 - ENV.len - 2;
  args[0] = payload & 255;
  args[1] = payload >> 8;
  r = capture(ID, (Bytes){args, payload + 2}, ENV, 0, 0);
  assert(!r.error && r.record.status == 39);
  args[0]++;
  rejected(ID, (Bytes){args, payload + 3}, ENV, ChildError_Invalid);
  rejected(ID, (Bytes){args, sizeof args}, EMPTY, ChildError_Invalid);
  rejected((Bytes){args + 2, 64}, EMPTY, EMPTY, ChildError_Denied);
  rejected((Bytes){args + 2, 65}, EMPTY, EMPTY, ChildError_Invalid);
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
#ifdef ALU_RUN_CHILD
  assert(!child_grant());
  assert(!setenv("ALUNAN_SPAWN", "/usr/bin/true", 1));
#endif
  assert(signal(SIGCHLD, SIG_IGN) == SIG_DFL && !child_grant());
  assert(signal(SIGCHLD, SIG_DFL) == SIG_IGN);
  assert(prepare_host());
#ifdef ALU_RUN_CHILD
  Result legacy = Spawn_run(NULL);
  assert(!legacy.error && !legacy.value && waits == 1);
#endif
  rejected(EMPTY, EMPTY, EMPTY, ChildError_Invalid);
  rejected(BYTES("bad.name"), EMPTY, EMPTY, ChildError_Invalid);
  rejected(BYTES("a\0b"), EMPTY, EMPTY, ChildError_Invalid);
  rejected(ID, EMPTY, EMPTY, ChildError_Denied);
  assert(!setenv("ALUNAN_TOOL_a-B_9", "relative", 1));
  rejected(ID, EMPTY, EMPTY, ChildError_Denied);
  assert(!setenv("ALUNAN_TOOL_a-B_9", "/absent/alunan-tool", 1));
  ToolResult r = capture(ID, EMPTY, EMPTY, 0, 0);
  assert(r.error == ChildError_Start(ENOENT).error && r.value == ENOENT);
#ifdef __linux__
  assert(waits == 1);
#else
  assert(!waits);
#endif
  assert(!setenv("ALUNAN_TOOL_a-B_9", path, 1));
  rejected(BYTES("a-B_"), EMPTY, EMPTY, ChildError_Denied);
  r = capture(ID, EMPTY, EMPTY, 0, 0);
  assert(!r.error && !r.record.status && !r.record.outTruncated && !r.record.errTruncated);
  rejected(ID, ARGS, EMPTY, ChildError_Denied);
  rejected(ID, BYTES("\0\0"), EMPTY, ChildError_Denied);
  assert(!setenv("ALUNAN_ARGV_a-B_9", "all ", 1));
  rejected(ID, ARGS, EMPTY, ChildError_Denied);
  assert(!setenv("ALUNAN_ARGV_a-B_9", "all", 1));
  rejected(ID, ARGS, ENV, ChildError_Denied);
  assert(!setenv("ALUNAN_ENV_a-B_9", "ALL", 1));
  rejected(ID, ARGS, ENV, ChildError_Denied);
  assert(!setenv("ALUNAN_ENV_a-B_9", "all", 1));
  rejected(ID, BYTES("\1"), EMPTY, ChildError_Invalid);
  rejected(ID, BYTES("\2\0x"), EMPTY, ChildError_Invalid);
  rejected(ID, BYTES("\3\0x\0y"), EMPTY, ChildError_Invalid);
  rejected(ID, ARGS, BYTES("\3\0A=\0"), ChildError_Invalid);
  rejected(ID, ARGS, BYTES("\2\0=x"), ChildError_Invalid);
  rejected(ID, ARGS, BYTES("\2\0AB"), ChildError_Invalid);
  rejected(ID, ARGS, BYTES("\2\0" "1="), ChildError_Invalid);
  rejected(ID, ARGS, BYTES("\4\0A-B="), ChildError_Invalid);
  rejected(ID, ARGS, BYTES("\3\0X=1\3\0X=2"), ChildError_Invalid);
  limits();
  fault = INTERRUPT;
  exact();
  assert(fault == NORMAL);
  r = capture(ID, ARGS, ENV, 0, 2);
  assert(!r.error && r.record.status == 37 && !r.record.outLen && r.record.outTruncated);
  assert(r.record.errLen == 2 && r.record.errTruncated && !memcmp(err, "er", 2));
  r = capture(ID, BYTES("\3\0" "127"), EMPTY, 0, 0);
  assert(!r.error && r.record.status == 127 && waits == 1);
  r = capture(ID, BYTES("\6\0signal"), EMPTY, 0, 0);
  assert(r.error == ChildError_Signalled(SIGKILL).error && r.value == SIGKILL && waits == 1);
  r = capture(ID, BYTES("\5\0large"), EMPTY, LARGE, LARGE);
  assert(!r.error && r.record.status == 38 && waits == 1);
  assert(r.record.outLen == LARGE && !r.record.outTruncated);
  assert(r.record.errLen == LARGE && r.record.errTruncated);
  for (int i = 0; i < LARGE; i++)
    assert(out[i] == 'o' && err[i] == 'e');

  r = capture(ID, BYTES("\5\0large"), EMPTY, 2, 1);
  assert(!r.error && r.record.status == 38 && waits == 1);
  assert(r.record.outLen == 2 && r.record.outTruncated && !memcmp(out, "oo", 2));
  assert(r.record.errLen == 1 && r.record.errTruncated && err[0] == 'e');

  int slots[LIMIT], count = 0;
  while ((slots[count] = dup(0)) >= 0)
    count++;
  assert(errno == EMFILE && count > 3);
  for (int i = 0; i < 3; i++)
    close(slots[--count]);
  rejected(ID, ARGS, ENV, ChildError_Capture(EMFILE));
  while (count)
    close(slots[--count]);

  fault = READ_ERROR_FAULT;
  r = capture(ID, BYTES("\5\0flood"), EMPTY, 3, 0);
  assert(r.error == ChildError_Capture(EIO).error && r.value == EIO && kills == 1 && waits == 1);
  for (int i = 0; i < 2; i++) {
    stop_signal = i ? SIGINT : SIGTERM;
    fault = STOP;
    r = capture(ID, BYTES("\5\0flood"), EMPTY, 0, 0);
    assert(r.error == ChildError_Cancelled.error && kills == 1 && waits == 1);
    rejected(ID, ARGS, ENV, ChildError_Cancelled);
    atomic_store(&stopping, 0);
  }
  deny_kill = 1;
  fault = STOP;
  r = capture(ID, BYTES("\5\0flood"), EMPTY, 0, 0);
  assert(r.error == ChildError_Signal(EPERM).error && r.value == EPERM && kills == 1 && waits == 1);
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
