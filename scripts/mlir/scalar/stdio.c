#include <stddef.h>
#include "../../../src/adr_0039_native_backend/runtime.c"

// The MLIR calling convention passes addresses. Keep the native Result layout private.
typedef struct { uint64_t error, value, second; } Outcome;
static void unpack(Outcome *out, Result result) {
    out->second = 0;
    out->value = result.value;
    out->error = result.error;
}

void alu_read(Outcome *out, Array *dest) { unpack(out, read_input(&input_fd, *dest)); }
void alu_stdout(Outcome *out, Bytes *src) { unpack(out, write_line(&output_fd, *src)); }
void alu_stderr(Outcome *out, Bytes *src) { unpack(out, write_line(&diagnostics_fd, *src)); }
void alu_argument(Bytes *out, Arguments *args, size_t *index) {
    *out = argument(*args, *index);
}
void alu_empty(Buffer *out) { *out = empty_buffer(); }
void alu_append(Outcome *out, Buffer *buf, Bytes *src, Allocator *alloc) {
    unpack(out, append(buf, *src, alloc));
}
void alu_release(Buffer *buf, Allocator *alloc) { release(buf, alloc); }

_Static_assert(READ_ERROR == 1 && WRITE_ERROR == 2, "MLIR error tags");
_Static_assert(sizeof(Buffer) == 24 && offsetof(Buffer, len) == 8, "MLIR buffer layout");
extern void alu_entry(intptr_t *, Arguments *, Allocator *);

int main(int argc, char **argv) {
    signal(SIGPIPE, SIG_IGN);
    intptr_t status;
    Arguments args = {argv, (size_t)argc};
    alu_entry(&status, &args, &system_allocator);
    return status >= 0 && status <= 255 ? (int)status : 2;
}
