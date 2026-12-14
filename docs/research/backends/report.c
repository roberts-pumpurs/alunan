#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

extern uint32_t matches(const uint8_t *, size_t, const uint8_t *, size_t);

typedef struct {
    const uint8_t *data;
    size_t len;
} Bytes;

typedef enum { WRITTEN, BROKEN_PIPE } WriteResult;

typedef struct {
    void *context;
    WriteResult (*line)(void *, Bytes);
} Output;

typedef struct {
    bool ok;
    union {
        bool matched;
        WriteResult error;
    };
} ReportResult;

ReportResult report(Bytes line, Bytes pattern, Output output) {
    if (!matches(line.data, line.len, pattern.data, pattern.len))
        return (ReportResult){.ok = true, .matched = false};

    WriteResult result = output.line(output.context, line);
    if (result != WRITTEN)
        return (ReportResult){.ok = false, .error = result};

    return (ReportResult){.ok = true, .matched = true};
}

#ifdef TEST_REPORT
#include <assert.h>

typedef struct {
    unsigned calls;
    Bytes expected;
    WriteResult reply;
} Writer;

static WriteResult write_line(void *context, Bytes line) {
    Writer *writer = context;
    ++writer->calls;
    assert(line.data == writer->expected.data && line.len == writer->expected.len);
    return writer->reply;
}

int main(void) {
    Bytes pattern = {(const uint8_t *)"ark", 3};
    Bytes line = {(const uint8_t *)"bark", 4};
    Bytes miss = {(const uint8_t *)"oak", 3};
    Writer writer = {.expected = line, .reply = WRITTEN};
    Output output = {&writer, write_line};

    ReportResult r = report(miss, pattern, output);
    assert(r.ok && !r.matched && writer.calls == 0);

    r = report(line, pattern, output);
    assert(r.ok && r.matched && writer.calls == 1);

    writer.reply = BROKEN_PIPE;
    r = report(line, pattern, output);
    assert(!r.ok && r.error == BROKEN_PIPE && writer.calls == 2);
}
#endif
