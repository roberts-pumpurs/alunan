#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef enum { OK, EMPTY, NEWLINE, PANIC } Tag;
typedef struct {
    Tag tag;
    bool value;
} Outcome;

static Outcome checkLength(size_t len) {
    return (Outcome){len == 0 ? EMPTY : OK, false};
}

static Outcome checkPattern(const uint8_t *bytes, size_t len) {
    Outcome length = checkLength(len);
    if (length.tag != OK)
        return length;
    for (size_t i = 0; i < len; ++i)
        if (bytes[i] == '\n')
            return (Outcome){NEWLINE, false};
    return (Outcome){OK, false};
}

static Outcome classify(const uint8_t *bytes, size_t len, bool broken) {
    Outcome checked = checkPattern(bytes, len);
    if (checked.tag != OK)
        return checked;
    if (broken)
        return (Outcome){PANIC, false};
    return (Outcome){OK, bytes[0] == '#'};
}

// An enclosing CatchPanic must distinguish a panic from a returned Err.
typedef struct {
    bool panicked;
    Outcome result;
} Caught;

Caught run(const uint8_t *bytes, size_t len, bool broken) {
    Outcome outcome = classify(bytes, len, broken);
    if (outcome.tag == PANIC)
        return (Caught){.panicked = true};
    return (Caught){.result = outcome};
}

#ifdef TEST_RAISE
#include <assert.h>

int main(void) {
    Caught empty = run(NULL, 0, true);
    assert(!empty.panicked && empty.result.tag == EMPTY);
    Caught newline = run((const uint8_t *)"a\nb", 3, true);
    assert(!newline.panicked && newline.result.tag == NEWLINE);
    Caught plain = run((const uint8_t *)"ark", 3, false);
    assert(!plain.panicked && plain.result.tag == OK && !plain.result.value);
    Caught hash = run((const uint8_t *)"#", 1, false);
    assert(!hash.panicked && hash.result.tag == OK && hash.result.value);
    assert(run((const uint8_t *)"#", 1, true).panicked);
}
#endif
