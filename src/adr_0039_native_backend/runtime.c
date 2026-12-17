#ifdef ALU_FREESTANDING
#include <stddef.h>
#include <stdint.h>
#ifdef __ARM_ARCH_6M__
// The EABI division routines lack stack records. Divide one bit at a time
// so the linked stack check covers every call, including 64-bit arithmetic.
// Before subtraction r never exceeds the dividend prefix read so far.
#define ALU_DIVIDE(bits, T) \
static T alu_divide##bits(T x, T y, int remainder) { \
    T q = 0, r = 0; \
    for (unsigned i = 0; i < bits; ++i) { \
        r = (r << 1) | (x >> (bits - 1)); \
        x <<= 1; \
        q <<= 1; \
        if (r >= y) { r -= y; q |= 1; } \
    } \
    return remainder ? r : q; \
}
ALU_DIVIDE(8, uint8_t)
ALU_DIVIDE(32, uint32_t)
ALU_DIVIDE(64, uint64_t)
#undef ALU_DIVIDE
#endif
#define abort() __builtin_trap()
#define _Exit(code) __builtin_trap()
static void *memcpy(void *dst, const void *src, size_t n) {
    for (size_t i = 0; i < n; i++) ((uint8_t*)dst)[i] = ((const uint8_t*)src)[i];
    return dst;
}
static void *memset(void *dst, int byte, size_t n) {
    for (size_t i = 0; i < n; i++) ((uint8_t*)dst)[i] = (uint8_t)byte;
    return dst;
}
static int memcmp(const void *a, const void *b, size_t n) {
    for (size_t i = 0; i < n; i++) {
        int d = ((const uint8_t*)a)[i] - ((const uint8_t*)b)[i];
        if (d) return d;
    }
    return 0;
}
#else
#include <errno.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#endif

// A native error keeps its errno until the caller matches a portable cause.
// The component and board ABIs have no errno namespace.
#ifdef ALU_FREESTANDING
enum { IO_DENIED=1, IO_WOULD_BLOCK, IO_ENCODING, IO_PIPE, IO_FULL, IO_QUOTA,
       IO_INTR, IO_TIMEOUT, IO_RESET, IO_NOT_CONNECTED, IO_CANCELLED, IO_CLOSED };
#else
enum { IO_DENIED=EACCES, IO_WOULD_BLOCK=EAGAIN, IO_ENCODING=EILSEQ,
       IO_PIPE=EPIPE, IO_FULL=ENOSPC, IO_QUOTA=EDQUOT,
       IO_INTR=EINTR, IO_TIMEOUT=ETIMEDOUT, IO_RESET=ECONNRESET,
       IO_NOT_CONNECTED=ENOTCONN, IO_CANCELLED=ECANCELED, IO_CLOSED=EBADF };
#endif
#define IO_ZERO (SIZE_MAX - 2)
#define IO_BINDING (SIZE_MAX - 1)
static uint64_t write_cause(uint64_t code) {
#ifndef ALU_FREESTANDING
    if (code == EPERM) return IO_DENIED;
#endif
    return code;
}
static uint64_t read_cause(uint64_t code) {
    switch (write_cause(code)) {
    case IO_DENIED: return IO_DENIED;
    case IO_INTR: case IO_TIMEOUT: case IO_RESET: case IO_NOT_CONNECTED: case IO_CANCELLED:
    case IO_WOULD_BLOCK: case IO_ENCODING: case IO_BINDING: case SIZE_MAX: return code;
    default: return 0;
    }
}

typedef struct { const uint8_t *data; size_t len; } Bytes;
typedef struct { const Bytes *data; size_t len; } TextParts;
typedef struct { char **data; size_t len; } Arguments;
typedef struct { uint8_t *data; size_t len; } Array;
typedef struct { Array parts[2]; } SlicePair;
typedef struct { uint8_t *data; size_t len, capacity; } Buffer;
typedef struct {
    void *context;
    uint8_t *(*allocate)(void *, size_t);
    void (*release)(void *, uint8_t *);
} Allocator;

enum Error { OK, READ_ERROR, WRITE_ERROR, OUT_OF_MEMORY, FULL, OVERFLOW, BOUNDS_ERROR, PANIC_INFO, UTF8_INVALID, UTF8_INCOMPLETE = 255 };
// PANIC_INFO uses variant 0 for panic and 1 for Raise<PanicInfo>.
// Each cause has an error tag, a payload variant and a scalar union tag.
// Keep both payload words intact, including every bit of a u64 or Float.
#define RESULT_HEADER uint16_t variant; uint8_t error, cause, next_cause, \
    cause_variant, next_variant, member:4, next_member:4
typedef struct { RESULT_HEADER; uint64_t value; } Result;
typedef struct { RESULT_HEADER; uint64_t value, second; } WideResult;
typedef struct { Result p0, p1; } ResultPair;
typedef struct { WideResult p0; Result p1; } WideLeftPair;
typedef struct { Result p0; WideResult p1; } WideRightPair;
typedef struct { WideResult p0, p1; } WidePair;
typedef struct { RESULT_HEADER; union { struct { uint64_t value, second; }; Bytes text; }; } TextResult;
typedef struct { RESULT_HEADER; union { struct { uint64_t value, second; }; Result inner; }; } NestedResult;
typedef struct { RESULT_HEADER; union { struct { uint64_t value, second; }; WideResult inner; }; } WideNestedResult;
typedef struct { RESULT_HEADER; union { struct { uint64_t value, second; }; Buffer buffer; }; } BufferResult;
typedef struct { RESULT_HEADER; union { uint64_t value; Buffer buffer; }; uint64_t second; } WideBufferResult;
typedef struct { void *context; Result (*call)(void *, Array); } Reader;
typedef struct { void *context; Result (*call)(void *, Bytes);
    Result (*append_some)(void *, Bytes);
    int (*sync)(void *);
} Writer;

static Result checked_add(uint64_t a, uint64_t b, uint64_t max) {
    if (b > max - a) return (Result){.error=OVERFLOW, .value=0};
    return (Result){.error=OK, .value=a + b};
}

static Result get_byte(Bytes bytes, size_t index) {
    if (index >= bytes.len) return (Result){.error=BOUNDS_ERROR, .value=0};
    return (Result){.error=OK, .value=bytes.data[index]};
}

#ifndef ALU_FREESTANDING
static Bytes argument(Arguments argv, size_t i) {
    return (Bytes){(const uint8_t *)argv.data[i], strlen(argv.data[i])};
}

static int input_fd = STDIN_FILENO, output_fd = STDOUT_FILENO, diagnostics_fd = STDERR_FILENO;
static _Atomic _Bool invalid_input;
#ifdef ALU_NETWORK
static int stdio_ready(int fd, _Bool writing);
#endif
static size_t io_request_size(size_t len) {
#ifdef __linux__
    if (len > 0x7ffff000) return 0x7ffff000;
#endif
    return len;
}

static Result read_input(void *context, Array dest) {
    if (!dest.len) return (Result){0};
    if (*(int *)context < 0) return (Result){.error=READ_ERROR, .value=EBADF};
    if (context == &input_fd && atomic_load(&invalid_input))
        return (Result){.error=READ_ERROR, .value=IO_BINDING};
    size_t request = io_request_size(dest.len);
    ssize_t n;
    do {
#ifdef ALU_NETWORK
        if (context == &input_fd && !stdio_ready(input_fd, 0))
            return (Result){.error=READ_ERROR, .value=errno};
#endif
        n = read(*(int *)context, dest.data, request);
    } while (n < 0 && errno == EINTR);
    if (n < 0) return (Result){.error=READ_ERROR, .value=errno};
    if ((size_t)n > request) {
        if (context == &input_fd) atomic_store(&invalid_input, 1);
        return (Result){.error=READ_ERROR, .value=IO_BINDING};
    }
    return (Result){.error=OK, .value=(size_t)n};
}

static Result write_prefix(int fd, Bytes src) {
    if (!src.len) return (Result){0};
    if (fd < 0) return (Result){.error=WRITE_ERROR, .value=EBADF};
    size_t request = io_request_size(src.len);
    ssize_t n;
    do {
#ifdef ALU_NETWORK
        if ((fd == output_fd || fd == diagnostics_fd) && !stdio_ready(fd, 1))
            return (Result){.error=WRITE_ERROR, .value=errno};
#endif
        n = write(fd, src.data, request);
    } while (n < 0 && errno == EINTR);
    if (n < 0) return (Result){.error=WRITE_ERROR, .value=errno};
    if ((size_t)n > request) return (Result){.error=WRITE_ERROR, .value=IO_BINDING};
    return (Result){.value=(size_t)n};
}

static size_t write_all(int fd, const uint8_t *data, size_t len) {
    while (len) {
        Result r = write_prefix(fd, (Bytes){data, len});
        if (r.error) return r.value;
        if (!r.value) return IO_ZERO;
        data += r.value;
        len -= r.value;
    }
    return 0;
}

static Result write_line(void *context, Bytes bytes) {
    int fd = *(int *)context;
    size_t error = write_all(fd, bytes.data, bytes.len);
    if (!error) error = write_all(fd, (const uint8_t *)"\n", 1);
    return (Result){.error=error ? WRITE_ERROR : OK, .value=error};
}

static Reader input = {&input_fd, read_input};
static Writer output = {&output_fd, write_line};
static Writer diagnostics = {&diagnostics_fd, write_line};

static uint8_t *system_allocate(void *context, size_t size) { return malloc(size); }
static void system_release(void *context, uint8_t *block) { free(block); }
static Allocator system_allocator = {NULL, system_allocate, system_release};
#endif

// Even a zero-length subslice must have a valid base for pointer addition.
static Buffer empty_buffer(void) {
    static uint8_t empty;
    return (Buffer){&empty, 0, 0};
}

static void release(Buffer *b, Allocator *a) {
    if (b->capacity) a->release(a->context, b->data);
    *b = empty_buffer();
}

static Result append(Buffer *b, Bytes bytes, Allocator *a) {
    if (bytes.len > b->capacity - b->len) {
        if (!a) return (Result){.error=FULL, .value=0};
        if (bytes.len > SIZE_MAX - b->len) return (Result){.error=OUT_OF_MEMORY, .value=0};
        size_t capacity = b->capacity > SIZE_MAX / 2 ? SIZE_MAX : b->capacity * 2;
        if (capacity < b->len + bytes.len) capacity = b->len + bytes.len;
        uint8_t *next = a->allocate(a->context, capacity);
        if (!next) return (Result){.error=OUT_OF_MEMORY, .value=0};
        if (b->len) memcpy(next, b->data, b->len);
        if (b->capacity) a->release(a->context, b->data);
        b->data = next;
        b->capacity = capacity;
    }
    if (bytes.len) memcpy(b->data + b->len, bytes.data, bytes.len);
    b->len += bytes.len;
    return (Result){.error=OK, .value=0};
}

#ifndef ALU_FREESTANDING
static Result sync_file(Writer writer, Result failed) {
    if (!writer.sync) return failed;
    int status = writer.sync(writer.context);
    if (!status) return (Result){0};
#ifdef SyncError_Failed
    failed.value = status - 1;
#endif
    return failed;
}

static Result append_some(Writer writer, Bytes data) {
    if (!data.len) return (Result){0};
    Result r;
    if (writer.append_some) {
        r = writer.append_some(writer.context, data);
    } else {
        r = writer.call(writer.context, data);
        if (!r.error) r.value = data.len;
    }
    if (!r.error && r.value > data.len)
        return (Result){.error=WRITE_ERROR, .value=IO_BINDING};
    if (!r.error && !r.value)
        return (Result){.error=WRITE_ERROR, .value=IO_ZERO};
    return r;
}
#endif
