#include <stdio.h>

static int fail(const char *message) {
    fprintf(stderr, "%s\n", message);
    return 2;
}

static int failed_result(uint32_t error, size_t value) {
    switch (error) {
    case READ_ERROR:
        if (value == IO_CANCELLED) return fail("read failed: cancelled");
        if (value == IO_BINDING) return fail("read failed: invalid provider count");
        if (!value) return fail("read failed: other error");
        if (value == SIZE_MAX) return fail("read failed: line too long");
        fprintf(stderr, "read failed: %s\n", io_error(value));
        break;
    case WRITE_ERROR:
        if (value == IO_CANCELLED) return fail("write failed: cancelled");
        if (value == IO_BINDING) return fail("write failed: invalid provider count");
        if (value == IO_ZERO) return fail("write failed: write zero");
        fprintf(stderr, "write failed: %s\n", io_error(value));
        break;
    case OUT_OF_MEMORY: return fail("out of memory");
    case FULL: return fail("buffer full");
    case OVERFLOW: return fail("offset overflow");
    case BOUNDS_ERROR: return fail("byte index out of bounds");
    case PANIC_INFO:
        fprintf(stderr, "panic code %zu\n", value);
        break;
    case UTF8_INVALID:
    case UTF8_INCOMPLETE:
        fprintf(stderr, "%s UTF-8 at byte %zu\n",
                error == UTF8_INCOMPLETE ? "incomplete" : "invalid", value);
        break;
    default: return fail("unhandled enum error in streaming entry");
    }
    return 2;
}
