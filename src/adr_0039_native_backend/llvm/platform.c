// The compiler links this module once per program. It supplies the reachable
// operations and error tags as constants before LLVM removes unused imports.
#include "../runtime.c"

extern const uint64_t alu_platform_spawn;   // Spawn.run
extern const uint64_t alu_platform_capture; // 0 none, 1 capture, 2 capturePair
extern const uint64_t alu_platform_threads; // 0 none, 1 one or all, 2 all
extern const uint64_t alu_platform_stop;    // Install shutdown handlers without Spawn.
extern const uint64_t alu_platform_shared, alu_platform_transfer;
extern const uint64_t alu_tag_SharedError, alu_tag_TransferError;
extern const uint64_t alu_tag_RandomError, alu_tag_ClockError;
extern const uint64_t alu_tag_ChildError, alu_tag_ToolError;

// A fieldless case stores its ordinal in value. A payload case uses the
// one-based variant in the header, leaving value for the payload.
#define CASE(family, index) ((Result){.error = alu_tag_##family, .value = index})
#define PAYLOAD(family, index, n) \
  ((Result){.error = alu_tag_##family, .variant = (index) + 1, .value = (n)})

#define ALU_RandomError
#define RandomError_Range CASE(RandomError, 0)
#define RandomError_Denied CASE(RandomError, 1)
#define RandomError_Unsupported CASE(RandomError, 2)
#define RandomError_BindingError CASE(RandomError, 3)
#define RandomError_Io(n) PAYLOAD(RandomError, 4, n)
#define ClockError_Range CASE(ClockError, 1)
#define ClockError_Denied CASE(ClockError, 2)
#define ClockError_Unsupported CASE(ClockError, 3)
#define ClockError_BindingError CASE(ClockError, 4)
#define ClockError_Io(n) PAYLOAD(ClockError, 5, n)
#define ChildError_Start(n) PAYLOAD(ChildError, 0, n)
#define ChildError_Signalled(n) PAYLOAD(ChildError, 1, n)
#define ChildError_Cancelled CASE(ChildError, 2)
#define ChildError_Wait(n) PAYLOAD(ChildError, 3, n)
#define ChildError_Signal(n) PAYLOAD(ChildError, 4, n)
#define ToolError_Child(n) PAYLOAD(ToolError, 0, n)
#define ToolError_Denied CASE(ToolError, 1)
#define ToolError_Invalid CASE(ToolError, 2)
#define ToolError_Capture(n) PAYLOAD(ToolError, 3, n)

#define SharedError_Range CASE(SharedError, 0)
#define SharedError_Cancelled CASE(SharedError, 1)
#define TransferError_Pair(n) PAYLOAD(TransferError, 0, n)
#define TransferError_Send(n) PAYLOAD(TransferError, 1, n)
#define TransferError_Receive(n) PAYLOAD(TransferError, 2, n)
#define TransferError_Truncated CASE(TransferError, 3)
#define TransferError_InvalidGrant CASE(TransferError, 4)
#define TransferError_Read(n) PAYLOAD(TransferError, 5, n)
#define TransferError_Close(n) PAYLOAD(TransferError, 6, n)
#define TransferError_SendClose(n) PAYLOAD(TransferError, 7, n)
#define TransferError_ReceiveClose(n) PAYLOAD(TransferError, 8, n)
#define TransferError_TruncatedClose CASE(TransferError, 9)
#define TransferError_InvalidGrantClose CASE(TransferError, 10)
#define TransferError_ReadClose(n) PAYLOAD(TransferError, 11, n)

// All fields, including Bool and u32, occupy a full LLVM slot.
typedef struct { uint64_t ticks; } Mark;
typedef struct { int64_t seconds; uint64_t nanos; } WallInstant;
typedef struct {
  uint64_t status, out_len, err_len, out_truncated, err_truncated;
} ToolOutput;
typedef struct { ToolOutput first, second; } ToolPairOutput;
#define RECORD_RESULT(record_type) \
  struct { RESULT_HEADER; union { uint64_t value; record_type record; }; }

typedef RECORD_RESULT(Mark) MarkResult;
typedef RECORD_RESULT(WallInstant) WallResult;
typedef RECORD_RESULT(ToolOutput) ToolResult;
typedef RECORD_RESULT(ToolPairOutput) ToolPairResult;
#define MonoNowResult MarkResult
#define WallNowResult WallResult
static MarkResult MonoNow_failed(Result e) {
  return (MarkResult){.error = e.error, .variant = e.variant, .value = e.value};
}
static WallResult WallNow_failed(Result e) {
  return (WallResult){.error = e.error, .variant = e.variant, .value = e.value};
}

typedef struct { size_t f0; } WorkerCut;
typedef struct { const WorkerCut *data; size_t len; } WorkerCuts;
#define ALU_PARALLEL
#define ALU_SINGLE_WORKER
#define ALU_SPLIT_WORKERS
#define ALU_PARTITION_WORKERS
#define ALU_CUT_WORKERS
#include "../../adr_0071_host_environments/native.c"

#include "../../adr_0071_host_environments/shared.c"
#include "../../adr_0071_host_environments/transfer.c"

#define ALU_RUN_CHILD
#define ALU_TOOL
#define ALU_TOOL_PAIR
#include "../../adr_0071_host_environments/child.c"

// Match child.c's child_grant using link-time constants in place of its
// preprocessor flags. A run-only program needs no tool grants.
static int child_grants(void) {
  if (alu_platform_spawn) {
    child_path = getenv("ALUNAN_SPAWN");
    if (!child_path || child_path[0] != '/')
      return 0;
  }
  if (alu_platform_capture) {
    const char *tools = getenv("ALUNAN_TOOLS");
    if (!tools || strcmp(tools, "1"))
      return 0;
  }
  if (alu_platform_capture == 2) {
    const char *pair = getenv("ALUNAN_PARALLEL_TOOLS");
    if (!pair || strcmp(pair, "1"))
      return 0;
  }
  struct sigaction action;
  sigset_t mask;
  return !sigaction(SIGCHLD, NULL, &action) && action.sa_handler == SIG_DFL &&
         !(action.sa_flags & SA_NOCLDWAIT) && !sigprocmask(SIG_SETMASK, NULL, &mask) &&
         !sigismember(&mask, SIGTERM) && !sigismember(&mask, SIGINT);
}

void alu_platform_prepare(uint64_t *out) {
  *out = 2;
  if (alu_platform_transfer && !transfer_grant())
    return;
  if (alu_platform_threads) {
    const char *grant = getenv("ALUNAN_THREADS");
    if (!grant || (strcmp(grant, "all") &&
                   (alu_platform_threads != 1 || strcmp(grant, "one"))))
      return;
  }
  int child = alu_platform_spawn || alu_platform_capture;
  if (child && !child_grants())
    return;
  if (child || alu_platform_stop) {
    struct sigaction action = {.sa_handler = request_stop};
    if (sigemptyset(&action.sa_mask) || sigaction(SIGINT, &action, NULL) ||
        sigaction(SIGTERM, &action, NULL))
      return;
  }
  if (alu_platform_shared && !attach_shared())
    return;
  *out = 0;
}

void alu_platform_finish(uint64_t *out) {
  *out = alu_platform_shared && detach_shared();
}

// All providers must observe the flag set by the installed signal handler.
_Atomic int *alu_platform_stopping(void) { return &stopping; }

static Bytes bytes(const uint64_t *arg) {
  return (Bytes){(const uint8_t *)arg[0], arg[1]};
}
static Array array(const uint64_t *arg) {
  return (Array){(uint8_t *)arg[0], arg[1]};
}

void alu_Stdout_writeWhenReady(uint64_t *out, void *ctx, uint64_t *src) {
  Result r = Stdout_writeWhenReady(ctx, bytes(src));
  memcpy(out, &r, sizeof r);
}
void alu_Stderr_writeWhenReady(uint64_t *out, void *ctx, uint64_t *src) {
  Result r = Stderr_writeWhenReady(ctx, bytes(src));
  memcpy(out, &r, sizeof r);
}
void alu_SharedRead_byte(uint64_t *out, void *ctx, uint64_t *offset) {
  Result r = SharedRead_byte(ctx, *offset);
  memcpy(out, &r, sizeof r);
}
void alu_HandleExport_transfer(uint64_t *out, void *ctx, uint64_t *dest) {
  Result r = HandleExport_transfer(ctx, array(dest));
  memcpy(out, &r, sizeof r);
}
void alu_Entropy_fill(uint64_t *out, void *ctx, uint64_t *dest) {
  Result r = Entropy_fill(ctx, array(dest));
  memcpy(out, &r, sizeof r);
}
void alu_MonoNow_now(uint64_t *out, void *ctx) {
  MarkResult r = MonoNow_now(ctx);
  memcpy(out, &r, sizeof r);
}
void alu_WallNow_now(uint64_t *out, void *ctx) {
  WallResult r = WallNow_now(ctx);
  memcpy(out, &r, sizeof r);
}
void alu_Spawn_run(uint64_t *out, void *ctx) {
  Result r = Spawn_run(ctx);
  memcpy(out, &r, sizeof r);
}
void alu_Spawn_capture(uint64_t *out, void *ctx, uint64_t *tool, uint64_t *args,
                       uint64_t *env, uint64_t *stdout_buf, uint64_t *stderr_buf) {
  ToolResult r = Spawn_capture(ctx, bytes(tool), bytes(args), bytes(env),
                               array(stdout_buf), array(stderr_buf));
  memcpy(out, &r, sizeof r);
}
void alu_Spawn_capturePair(uint64_t *out, void *ctx,
                           uint64_t *tool1, uint64_t *args1, uint64_t *env1,
                           uint64_t *out1, uint64_t *err1,
                           uint64_t *tool2, uint64_t *args2, uint64_t *env2,
                           uint64_t *out2, uint64_t *err2) {
  ToolPairResult r = Spawn_capturePair(ctx,
      bytes(tool1), bytes(args1), bytes(env1), array(out1), array(err1),
      bytes(tool2), bytes(args2), bytes(env2), array(out2), array(err2));
  memcpy(out, &r, sizeof r);
}

void alu_Threads_post(uint64_t *out, void *ctx, uint64_t *worker, uint64_t *word) {
  *out = Threads_post(ctx, *worker, *word);
}

void alu_Threads_receiveWord(uint64_t *out, void *ctx, uint64_t *ms) {
  *out = Threads_receiveWord(ctx, *ms);
}

void alu_Threads_count(uint64_t *out, void *ctx) { *out = Threads_count(ctx); }
void alu_Threads_stopping(uint64_t *out, void *ctx) { *out = Threads_stopping(ctx); }

// Each worker borrows the callback table until join. Arguments and results
// live on the worker stack so simultaneous calls share only the context.
typedef void (*Unary)(uint64_t *, void *, uint64_t *);
typedef void (*Binary)(uint64_t *, void *, uint64_t *, uint64_t *);

static intptr_t invoke_parallel(void *context, size_t index, size_t count) {
  uint64_t *table = context, status, i = index, n = count;
  ((Binary)table[1])(&status, (void *)table[0], &i, &n);
  return status;
}
static intptr_t invoke_bytes(void *context, Bytes data) {
  uint64_t *table = context, status, view[] = {(uint64_t)data.data, data.len};
  ((Unary)table[1])(&status, (void *)table[0], view);
  return status;
}
static intptr_t invoke_mutable(void *context, Array data) {
  return invoke_bytes(context, (Bytes){data.data, data.len});
}
static intptr_t invoke_part(void *context, size_t index, Array data) {
  uint64_t *table = context, status, i = index;
  uint64_t view[] = {(uint64_t)data.data, data.len};
  ((Binary)table[1])(&status, (void *)table[0], &i, view);
  return status;
}

void alu_parallel(uint64_t *out, uint64_t *table) {
  *out = run_parallel(table, invoke_parallel);
}
void alu_consume_worker(uint64_t *out, uint64_t *table, uint64_t *data) {
  ByteJob job = {.context = table, .invoke = invoke_bytes};
  *out = consume_worker(&job, bytes(data));
}
void alu_mutate_worker(uint64_t *out, uint64_t *table, uint64_t *data) {
  MutableByteJob job = {.context = table, .invoke = invoke_mutable};
  *out = mutate_worker(&job, array(data));
}
void alu_split_workers(uint64_t *out, uint64_t *table, uint64_t *at, uint64_t *data) {
  SplitJob job = {.context = table, .invoke = invoke_part};
  *out = split_workers(&job, *at, array(data));
}
void alu_partition_workers(uint64_t *out, uint64_t *table, uint64_t *count, uint64_t *data) {
  PartitionJob job = {.context = table, .invoke = invoke_part};
  *out = partition_workers(&job, *count, array(data));
}
void alu_cut_workers(uint64_t *out, uint64_t *table, uint64_t *count,
                     uint64_t *data, uint64_t *cuts) {
  CutJob job = {.context = table, .invoke = invoke_part,
                .cuts = {(const WorkerCut *)cuts[0], cuts[1]}};
  *out = cut_workers(&job, *count, array(data));
}
