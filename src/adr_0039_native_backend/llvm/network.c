// Darwin adapters for the LLVM backend's 64-bit slots. The program supplies
// constants so the linker can discard providers outside its host grants.
#define _XOPEN_SOURCE 700
#define _DARWIN_C_SOURCE 1
#define ALU_NETWORK
#define ALU_EXTERNAL_STOPPING
#define ALU_PARALLEL
#include "../runtime.c"
#include "../../adr_0071_host_environments/native.c"

extern const uint64_t alu_net_connect, alu_net_resolve, alu_net_listen, alu_net_parallel;
extern const uint64_t alu_net_stdin, alu_net_stdout, alu_net_stderr;
extern const uint64_t alu_net_task_stdout, alu_net_task_stderr;
extern const uint64_t alu_net_frame_bytes, alu_net_outbound_streams, alu_net_task_streams;
extern _Thread_local uint8_t *next_frame;

extern const uint64_t alu_tag_ConnectError, alu_tag_SocketCloseError;
#define ConnectError_Refused ((Result){.error = alu_tag_ConnectError, .value = 0})
#define ConnectError_TimedOut ((Result){.error = alu_tag_ConnectError, .value = 1})
#define ConnectError_Cancelled ((Result){.error = alu_tag_ConnectError, .value = 2})
#define ConnectError_Io(n) ((Result){.error = alu_tag_ConnectError, .variant = 4, .value = (n)})
#define ConnectError_NameNotFound ((Result){.error = alu_tag_ConnectError, .value = 4})
#define ConnectError_ResolutionFailed ((Result){.error = alu_tag_ConnectError, .value = 5})
#define ConnectError_AddressDenied ((Result){.error = alu_tag_ConnectError, .value = 6})
#define SocketCloseError_Interrupted ((Result){.error = alu_tag_SocketCloseError, .value = 0})
#define SocketCloseError_Io(n) ((Result){.error = alu_tag_SocketCloseError, .variant = 2, .value = (n)})

typedef struct { uint64_t f0; } TcpStream;
typedef struct { uint64_t f0; } ReadDeadline, WriteDeadline;
typedef struct {
  RESULT_HEADER;
  union { uint64_t value; ReadDeadline record; };
} DeadlineResult;
#define ReadDeadlineResult DeadlineResult
#define WriteDeadlineResult DeadlineResult

#define ALU_LISTEN
#define ALU_CONNECT
#define ALU_RESOLVE
#define ALU_EXTERNAL_OUTGOING
#define ALU_FRAME_BYTES alu_net_frame_bytes
// The provider's #if tests must include both nested paths. The preprocessor
// sees the enum name as zero. C uses the exact depths computed by frames::peak.
enum { LINKED_DEPTHS = 1 };
#define ALU_OUTBOUND_STREAMS (LINKED_DEPTHS ? alu_net_outbound_streams : 2)
#define ALU_TASK_STREAMS (LINKED_DEPTHS ? alu_net_task_streams : 2)
#define Threads_count(ctx) (alu_net_parallel ? Threads_count(ctx) : 1)
#include "../../adr_0071_host_environments/network.c"
#undef Threads_count
_Static_assert(sizeof(Stream) == 16432 && _Alignof(Stream) == 8, "LLVM outgoing TLS layout");

// Reuse the inherited descriptor and signal setup. Grant selection happens
// at link time, so only the selected entry points may read their environment.
#undef ALU_PARALLEL
#undef ALU_LISTEN
#undef ALU_CONNECT
#undef ALU_RESOLVE
#define ALU_BIND_STDIO
#define ALU_USE_STDIN alu_net_stdin
#define ALU_USE_STDOUT alu_net_stdout
#define ALU_USE_STDERR alu_net_stderr
#define ALU_TASK_STDOUT alu_net_task_stdout
#define ALU_TASK_STDERR alu_net_task_stderr
#include "../../adr_0071_host_environments/launch.c"

void alu_network_prepare(uint64_t *out) {
  *out = 1;
  if (!bind_standard_streams())
    return;
  if (alu_net_parallel) {
    const char *workers = getenv("ALUNAN_THREADS");
    if (!workers || strcmp(workers, "all"))
      return;
  }
  if (alu_net_resolve) {
    if (!resolver_grants(getenv("ALUNAN_RESOLVE"), getenv("ALUNAN_CONNECT")))
      return;
  } else if (alu_net_connect && !endpoint(getenv("ALUNAN_CONNECT"), &remote, 0)) {
    return;
  }
  if (!prepare_host() || (alu_net_listen && !listen_at(getenv("ALUNAN_LISTEN"))))
    return;
  *out = 0;
}

void alu_network_finish(uint64_t *out) {
  *out = alu_net_listen && close(listener);
}

static Array array(const uint64_t *slot) {
  return (Array){(uint8_t *)slot[0], slot[1]};
}

static Bytes bytes(const uint64_t *slot) {
  return (Bytes){(const uint8_t *)slot[0], slot[1]};
}

_Static_assert(sizeof(Result) == 16 && sizeof(DeadlineResult) == 16, "LLVM result layout");
static void result(uint64_t *out, Result value) {
  memcpy(out, &value, sizeof value);
}

void alu_Resolve_matches(uint64_t *out, void *ctx, uint64_t *authority) {
  *out = Resolve_matches(ctx, bytes(authority));
}

void alu_NetReceive_read(uint64_t *out, void *ctx, uint64_t *stream, uint64_t *dest) {
  result(out, NetReceive_read(ctx, (const TcpStream *)*stream, array(dest)));
}

void alu_NetReceive_wait(uint64_t *out, void *ctx, uint64_t *stream) {
  result(out, NetReceive_wait(ctx, (const TcpStream *)*stream));
}

void alu_NetReceive_deadline(uint64_t *out, void *ctx, uint64_t *stream, uint64_t *ms) {
  DeadlineResult r = NetReceive_deadline(ctx, (const TcpStream *)*stream, *ms);
  memcpy(out, &r, sizeof r);
}

void alu_NetReceive_readBefore(uint64_t *out, void *ctx, uint64_t *stream,
                               uint64_t *deadline, uint64_t *dest) {
  result(out, NetReceive_readBefore(ctx, (const TcpStream *)*stream,
                                    (const ReadDeadline *)*deadline, array(dest)));
}

void alu_NetReceive_readUntilBefore(uint64_t *out, void *ctx, uint64_t *stream,
                                    uint64_t *deadline, uint64_t *delimiter, uint64_t *dest) {
  result(out, NetReceive_readUntilBefore(ctx, (const TcpStream *)*stream,
                                         (const ReadDeadline *)*deadline, *delimiter, array(dest)));
}

void alu_NetSend_deadline(uint64_t *out, void *ctx, uint64_t *stream, uint64_t *ms) {
  DeadlineResult r = NetSend_deadline(ctx, (const TcpStream *)*stream, *ms);
  memcpy(out, &r, sizeof r);
}

void alu_NetSend_writeBefore(uint64_t *out, void *ctx, uint64_t *stream,
                             uint64_t *deadline, uint64_t *data) {
  result(out, NetSend_writeBefore(ctx, (const TcpStream *)*stream,
                                  (const WriteDeadline *)*deadline, bytes(data)));
}

void alu_NetSend_write(uint64_t *out, void *ctx, uint64_t *stream, uint64_t *data) {
  result(out, NetSend_write(ctx, (const TcpStream *)*stream, bytes(data)));
}

// An operation table stores the closure context followed by its method.
// Pass the address of the loan slot, never a copy of the stream token.
typedef void (*StreamMethod)(uint64_t *, void *, uint64_t *);

static void invoke(uint64_t *out, uint64_t *table, const TcpStream *stream) {
  uint64_t loan = (uint64_t)stream;
  ((StreamMethod)table[1])(out, (void *)table[0], &loan);
}

static Result scalar_visit(void *table, const TcpStream *stream) {
  uint64_t value = 0;
  invoke(&value, table, stream);
  return (Result){.value = value};
}

static Result union_visit(void *table, const TcpStream *stream) {
  uint64_t value[2];
  invoke(value, table, stream);
  return (Result){.variant = value[1], .value = value[0]};
}

static void pair(uint64_t *out, ResultPair results) {
  result(out, results.p0);
  result(out + 2, results.p1);
}

void alu_connect(uint64_t *out, uint64_t *table) {
  pair(out, with_connection(table, scalar_visit, &numeric_peer, 1));
}

void alu_connect_union(uint64_t *out, uint64_t *table) {
  pair(out, with_connection(table, union_visit, &numeric_peer, 1));
}

void alu_resolve(uint64_t *out, uint64_t *table) {
  pair(out, with_resolved_connection(table, scalar_visit));
}

void alu_resolve_union(uint64_t *out, uint64_t *table) {
  pair(out, with_resolved_connection(table, union_visit));
}

static uint8_t serve_visit(void *table, const TcpStream *stream) {
  uint64_t unit;
  invoke(&unit, table, stream);
  return 0;
}

static intptr_t drive_connections(void *ctx) {
  uint64_t *table = ctx, result;
  ((void (*)(uint64_t *, void *))table[1])(&result, (void *)table[0]);
  return (intptr_t)result;
}

void alu_serve(uint64_t *out, uint64_t *driver, uint64_t *table) {
  *out = serve_connections(driver, drive_connections, table, serve_visit);
}

void alu_NetAccept_poll(uint64_t *out, void *ctx, uint64_t *limit) {
  result(out, NetAccept_poll(ctx, *limit));
}

void alu_NetAccept_pollFor(uint64_t *out, void *ctx, uint64_t *limit, uint64_t *ms) {
  result(out, NetAccept_pollFor(ctx, *limit, *ms));
}

void alu_NetAccept_ready(uint64_t *out, void *ctx) {
  *out = NetAccept_ready(ctx);
}

void alu_NetAccept_resume(uint64_t *out, void *ctx, uint64_t *slot, uint64_t *budget) {
  *out = NetAccept_resume(ctx, *slot, *budget);
}

// Workers and inherited streams share the dispatcher's cancellation state.
typedef void (*WorkerMethod)(uint64_t *, void *, uint64_t *, uint64_t *);

static intptr_t worker_visit(void *ctx, size_t index, size_t count) {
  uint64_t *table = ctx, i = index, n = count, status;
  ((WorkerMethod)table[1])(&status, (void *)table[0], &i, &n);
  return (intptr_t)status;
}

void alu_net_parallel_run(uint64_t *out, uint64_t *table) {
  *out = run_parallel(table, worker_visit);
}

void alu_net_Threads_stopping(uint64_t *out, void *ctx) {
  *out = Threads_stopping(ctx);
}

void alu_net_Threads_post(uint64_t *out, void *ctx, uint64_t *worker, uint64_t *word) {
  *out = Threads_post(ctx, *worker, *word);
}

void alu_net_Threads_receiveWord(uint64_t *out, void *ctx, uint64_t *ms) {
  *out = Threads_receiveWord(ctx, *ms);
}

void alu_net_Threads_count(uint64_t *out, void *ctx) {
  *out = Threads_count(ctx);
}

void alu_net_read_input(uint64_t *out, void *ctx, uint64_t *dest) {
  result(out, read_input(&input_fd, array(dest)));
}

#define OUTPUT(entry) \
  void alu_net_##entry(uint64_t *out, void *ctx, uint64_t *data) { \
    result(out, entry(ctx, bytes(data))); \
  }
OUTPUT(Stdout_line)
OUTPUT(Stdout_write)
OUTPUT(Stdout_writeWhenReady)
OUTPUT(Stderr_line)
OUTPUT(Stderr_write)
OUTPUT(Stderr_writeWhenReady)
