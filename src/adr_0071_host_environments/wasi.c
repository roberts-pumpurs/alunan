// Canonical ABI bindings for the two command worlds. No Alunan allocator.
// Only referenced functions survive the core module link.
#define IMPORT(module, field)                                                  \
  __attribute__((import_module("wasi:" module "@" VERSION),                    \
                 import_name(field))) extern
enum { LIMIT = 4096 };
#if defined(USE_LIST)
#ifdef WASI_FILE
// A list of preopens owns nested strings. Keep their allocations disjoint
// until get-directories returns and all guest names have been checked.
static _Bool listing_preopens;
static size_t preopen_used;
static _Alignas(4) uint8_t preopen_storage[LIMIT];
#endif
// Other calls return at most one byte list, copied before the next import.
static uint8_t scratch[LIMIT];
__attribute__((export_name("cabi_realloc"))) void *
allocate_list(void *old, size_t prev, size_t align, size_t size) {
#ifdef WASI_FILE
  if (listing_preopens) {
    if (old || prev || (align != 1 && align != 4))
      abort();
    size_t start = (preopen_used + align - 1) & ~(align - 1);
    if (size > LIMIT - start)
      abort();
    preopen_used = start + size;
    return preopen_storage + start;
  }
#endif
  if (old || prev || align != 1 || size > LIMIT)
    abort();
  return scratch;
}
#endif
#ifdef ALU_RandomError
IMPORT("random/random", "get-random-bytes")
void random_bytes(uint64_t, Array *);
static Result Entropy_fill(void *ctx, Array dest) {
  if (dest.len > 256)
    return RandomError_Range;
  while (dest.len) {
    Array bytes;
    random_bytes(dest.len, &bytes);
    if (!bytes.len || bytes.len > dest.len)
      return RandomError_BindingError;
#ifndef P3
    if (bytes.len != dest.len)
      return RandomError_BindingError;
#endif
    memcpy(dest.data, bytes.data, bytes.len);
    dest.data += bytes.len;
    dest.len -= bytes.len;
  }
  return (Result){0};
}
#endif

#ifdef MonoNowResult
IMPORT("clocks/monotonic-clock", "now") uint64_t monotonic(void);
static MonoNowResult MonoNow_now(void *ctx) {
  return (MonoNowResult){.record = {monotonic()}};
}
#endif
#ifdef WallNowResult
typedef struct {
#ifdef P3
  int64_t seconds;
#else
  uint64_t seconds;
#endif
  uint32_t nanos;
} Instant;
#ifdef P3
IMPORT("clocks/system-clock", "now") void wall(Instant *);
#else
IMPORT("clocks/wall-clock", "now") void wall(Instant *);
#endif
static WallNowResult WallNow_now(void *ctx) {
  Instant t;
  wall(&t);
  if (t.nanos >= 1000000000)
    return WallNow_failed(ClockError_BindingError);
#ifndef P3
  if (t.seconds > INT64_MAX)
    return WallNow_failed(ClockError_Range);
#endif
  return (WallNowResult){.record = {(int64_t)t.seconds, t.nanos}};
}
#endif

enum State { NEW, OPEN, CLOSED, FAILED };
static enum State in_state;
static Result input_failure = {.error = READ_ERROR};
static uint32_t input_handle;
typedef struct {
  enum State state;
  size_t failure;
#ifndef P3
  uint32_t handle;
#endif
} OutputStream;
static OutputStream out, err;
#ifndef P3
typedef struct {
  uint8_t tag;
  uint32_t error;
} StreamError;
typedef struct {
  uint8_t failed;
  union {
    Array bytes;
    StreamError error;
  };
} ReadReply;
typedef struct {
  uint8_t failed;
  StreamError error;
} WriteReply;
IMPORT("cli/stdin", "get-stdin") uint32_t get_input(void);
IMPORT("cli/stdout", "get-stdout") uint32_t get_output(void);
IMPORT("cli/stderr", "get-stderr") uint32_t get_diagnostics(void);
IMPORT("io/streams", "[method]input-stream.blocking-read")
void read_chunk(uint32_t, uint64_t, ReadReply *);
IMPORT("io/streams", "[method]output-stream.blocking-write-and-flush")
void write_chunk(uint32_t, const uint8_t *, size_t, WriteReply *);
IMPORT("io/streams", "[resource-drop]input-stream") void drop_input(uint32_t);
IMPORT("io/streams", "[resource-drop]output-stream") void drop_output(uint32_t);
IMPORT("io/error", "[resource-drop]error") void drop_error(uint32_t);

static void finish_input(void) {
  drop_input(input_handle);
  in_state = CLOSED;
}
static Result receive(Array dest) {
  if (in_state == NEW) {
    input_handle = get_input();
    in_state = OPEN;
  }
  ReadReply r;
  read_chunk(input_handle, dest.len, &r);
  if (!r.failed && r.bytes.len && r.bytes.len <= dest.len) {
    memcpy(dest.data, r.bytes.data, r.bytes.len);
    return (Result){.value = r.bytes.len};
  }
  finish_input();
  if (r.failed == 1 && r.error.tag == 1)
    return (Result){0};
  if (r.failed == 1 && !r.error.tag)
    drop_error(r.error.error);
  else
    input_failure.value = IO_BINDING;
  in_state = FAILED;
  return input_failure;
}
static inline __attribute__((always_inline)) _Bool send_chunk(OutputStream *channel, Bytes src) {
  if (channel->state == NEW) {
    channel->handle = channel == &err ? get_diagnostics() : get_output();
    channel->state = OPEN;
  }
  WriteReply r;
  write_chunk(channel->handle, src.data, src.len, &r);
  if (!r.failed)
    return 1;
  if (r.failed == 1 && !r.error.tag)
    drop_error(r.error.error);
  else if (r.failed == 1 && r.error.tag == 1)
    channel->failure = IO_PIPE;
  else
    channel->failure = IO_BINDING;
  drop_output(channel->handle);
  return 0;
}
#else
// The synchronous canonical operations suspend the guest while the host
// drives a pending transfer. Bits 4..31 count elements, bits 0..3 report
// completion (0), dropped peer (1), or cancellation (2).
typedef struct {
  uint32_t stream, future;
} InputPair;
typedef struct {
  uint8_t failed, code;
} Outcome;
IMPORT("cli/stdin", "read-via-stream") void open_input(InputPair *);
IMPORT("cli/stdin", "[stream-read-0]read-via-stream")
uint32_t read_stream(uint32_t, uint8_t *, size_t);
IMPORT("cli/stdin", "[stream-drop-readable-0]read-via-stream")
void drop_input(uint32_t);
IMPORT("cli/stdin", "[future-read-1]read-via-stream")
uint32_t input_result(uint32_t, Outcome *);
IMPORT("cli/stdin", "[future-drop-readable-1]read-via-stream")
void drop_input_result(uint32_t);
#define OUTPUT_IMPORTS(name, module)                                           \
  IMPORT(module, "[stream-new-0]write-via-stream") uint64_t name##_new(void); \
  IMPORT(module, "write-via-stream") uint32_t name##_open(uint32_t);           \
  IMPORT(module, "[stream-write-0]write-via-stream")                           \
  uint32_t name##_write(uint32_t, const uint8_t *, size_t);                   \
  IMPORT(module, "[stream-drop-writable-0]write-via-stream")                   \
  void name##_drop(uint32_t);                                                 \
  IMPORT(module, "[future-read-1]write-via-stream")                            \
  uint32_t name##_result(uint32_t, Outcome *);                                \
  IMPORT(module, "[future-drop-readable-1]write-via-stream")                   \
  void name##_finish(uint32_t)
OUTPUT_IMPORTS(out, "cli/stdout");
OUTPUT_IMPORTS(err, "cli/stderr");
static uint32_t pending;
// wasi:cli/types.error-code in wasip3.wit.
static size_t cause(uint8_t code) {
  switch (code) {
  case 0:
    return 0;
  case 1:
    return IO_ENCODING;
  case 2:
    return IO_PIPE;
  default:
    return IO_BINDING;
  }
}
static void finish_input(void) {
  drop_input(input_handle);
  Outcome r;
  uint32_t status = input_result(pending, &r);
  drop_input_result(pending);
  in_state = status == 0 && !r.failed ? CLOSED : FAILED;
  if (!status && r.failed)
    input_failure.value = cause(r.code);
}
static Result receive(Array dest) {
  if (in_state == NEW) {
    InputPair p;
    open_input(&p);
    input_handle = p.stream;
    pending = p.future;
    in_state = OPEN;
  }
  uint32_t status = read_stream(input_handle, dest.data, dest.len);
  size_t n = status >> 4;
  uint32_t end = status & 15;
  if (end || !n || n > dest.len) {
    finish_input();
    if (n > dest.len || end > 2 || (!end && !n)) {
      in_state = FAILED;
      input_failure.value = IO_BINDING;
      return input_failure;
    }
    if (end == 2)
      in_state = FAILED;
  }
  // Bytes delivered with a terminal status precede the future's result.
  if (!n && in_state == FAILED)
    return input_failure;
  return (Result){.value = n};
}
static inline __attribute__((always_inline)) _Bool send_chunk(OutputStream *channel, Bytes src) {
  // Both entry points pass a constant channel. Keep each canonical
  // operation tied to the interface that created its stream and future.
#define SEND(op) (channel == &err ? err_##op : out_##op)
  uint64_t pair = SEND(new)();
  uint32_t future = SEND(open)((uint32_t)pair);
  uint32_t writer = pair >> 32;
  uint32_t end = 0;
  while (src.len && !end) {
    uint32_t status = SEND(write)(writer, src.data, src.len);
    size_t n = status >> 4;
    end = status & 15;
    if (n > src.len || end > 2 || (!end && !n)) {
      channel->failure = IO_BINDING;
      break;
    }
    src.data += n;
    src.len -= n;
  }
  SEND(drop)(writer);
  Outcome r;
  uint32_t status = SEND(result)(future, &r);
  SEND(finish)(future);
#undef SEND
  if (channel->failure == IO_BINDING || status)
    return 0;
  if (r.failed) {
    channel->failure = cause(r.code);
    return 0;
  }
  if (end == 1 && src.len)
    channel->failure = IO_PIPE;
  return !src.len && end != 2;
}
#endif

static Result read_input(void *ctx, Array dest) {
  if (!dest.len || in_state == CLOSED)
    return (Result){0};
  if (in_state == FAILED)
    return input_failure;
  if (dest.len > LIMIT)
    dest.len = LIMIT;
  return receive(dest);
}
static inline __attribute__((always_inline)) Result
stream_write(OutputStream *channel, Bytes src) {
  if (!src.len)
    return (Result){0};
  if (src.len > LIMIT)
    src.len = LIMIT;
  if (channel->state != FAILED && send_chunk(channel, src))
    return (Result){.value = src.len};
  channel->state = FAILED;
  return (Result){.error = WRITE_ERROR, .value = channel->failure};
}
static inline __attribute__((always_inline)) Result
stream_line(OutputStream *channel, Bytes src) {
  while (src.len) {
    Result r = stream_write(channel, src);
    if (r.error)
      return r;
    src.data += r.value;
    src.len -= r.value;
  }
  Result end = stream_write(channel, (Bytes){(const uint8_t *)"\n", 1});
  return end.error ? end : (Result){0};
}
static Result Stdout_write(void *ctx, Bytes src) {
  return stream_write(&out, src);
}
static Result Stdout_line(void *ctx, Bytes src) {
  return stream_line(&out, src);
}
static Result Stderr_write(void *ctx, Bytes src) {
  return stream_write(&err, src);
}
static Result Stderr_line(void *ctx, Bytes src) {
  return stream_line(&err, src);
}
static Reader input = {NULL, read_input};
static Writer output = {NULL, Stdout_line};
static Writer diagnostics = {NULL, Stderr_line};
static void finish_wasi(void) {
  if (in_state == OPEN)
    finish_input();
#ifndef P3
  if (out.state == OPEN)
    drop_output(out.handle);
  if (err.state == OPEN)
    drop_output(err.handle);
#endif
}
