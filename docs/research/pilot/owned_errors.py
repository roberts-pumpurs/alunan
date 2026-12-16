"""Measure the generated result layouts and force simultaneous use of both fields."""

from pathlib import Path
import re
import subprocess
import tempfile


def emitted(name):
    return subprocess.check_output(
        ["target/debug/alunan", "dump-c", f"tests/programs/{name}.alu"]
    )


def measure(source, probe):
    with tempfile.TemporaryDirectory() as folder:
        exe = Path(folder) / "probe"
        subprocess.run(
            ["xcrun", "clang", "-O2", "-std=c11", "-x", "c", "-", "-o", exe],
            input=b"#include <stddef.h>\n#define main guest_main\n" + source + probe.encode(),
            check=True,
        )
        subprocess.run([exe], check=True)


measure(emitted("finish-owned"), r"""
#undef main
#include <assert.h>
#include <stdio.h>
int main(void) {
    uint8_t bytes[] = "sent";
    Buffer owner = {bytes, 4, 4};
    WideBufferResult result = {.buffer=owner, .second=SIZE_MAX};
    assert(result.buffer.data == bytes && result.buffer.len == 4);
    assert(result.buffer.capacity == 4 && result.second == SIZE_MAX);
    printf("scalar %zu, paired %zu, buffer %zu, buffer plus cause %zu\n",
           sizeof(Result), sizeof(WideResult), sizeof(BufferResult), sizeof(result));
    printf("offset of overlapping second field %zu, separate field %zu\n",
           offsetof(BufferResult, second), offsetof(WideBufferResult, second));
}
""")

source = emitted("finish-record")
index = re.search(rb"} WideRecordResult(\d+);", source)[1].decode()
measure(source, r"""
#undef main
#include <assert.h>
#include <stdio.h>
int main(void) {
    uint8_t bytes[] = "sent";
    WideRecordResultID result = {.record={7, {bytes, 4, 4}}, .second=SIZE_MAX};
    assert(result.record.f0 == 7 && result.record.f1.data == bytes);
    assert(result.record.f1.len == 4 && result.record.f1.capacity == 4);
    assert(result.second == SIZE_MAX);
    printf("record %zu, result %zu, result plus cause %zu\n",
           sizeof(result.record), sizeof(RecordResultID), sizeof(result));
    printf("offset of overlapping second field %zu, separate field %zu\n",
           offsetof(RecordResultID, second), offsetof(WideRecordResultID, second));
}
""".replace("ResultID", "Result" + index))

measure(emitted("finish-file"), r"""
#undef main
#include <assert.h>
#include <stdio.h>
static Result append_probe(void *context, Bytes bytes) {
    return (Result){.value=*(size_t *)context + bytes.len};
}
static int close_probe(void *context) { return *(size_t *)context == 7; }
int main(void) {
    size_t id = 7;
    WideOpenResult result = {.file={{&id, append_probe}, close_probe}, .second=SIZE_MAX};
    Writer writer = result.file.writer;
    assert(writer.call(writer.context, (Bytes){0}).value == 7);
    assert(result.file.close(writer.context) && result.second == SIZE_MAX);
    printf("file %zu, open result %zu, open result plus cause %zu\n",
           sizeof(result.file), sizeof(OpenResult), sizeof(result));
    printf("offset of overlapping second field %zu, separate field %zu\n",
           offsetof(OpenResult, second), offsetof(WideOpenResult, second));
}
""")

source = emitted("finish-recovery-direct")
index = re.search(rb"} WideRecovery(\d+);", source)[1].decode()
measure(source, r"""
#undef main
#include <assert.h>
#include <stdio.h>
int main(void) {
    uint8_t bytes[] = "data";
    WideRecoveryID result = {.value=SIZE_MAX, .second=SIZE_MAX-1,
                             .record={7, {bytes, 4, 4}}};
    assert(result.value == SIZE_MAX && result.second == SIZE_MAX-1);
    assert(result.record.f0 == 7 && result.record.f1.data == bytes);
    assert(result.record.f1.len == 4 && result.record.f1.capacity == 4);
    printf("ticket %zu, retry %zu, work plus retry %zu, separate results %zu\n",
           sizeof(result.record), sizeof(RecoveryID), sizeof(result),
           sizeof(Result) + sizeof(RecoveryID));
    printf("work offset %zu, reason %zu, ticket %zu\n",
           offsetof(WideRecoveryID, value), offsetof(WideRecoveryID, second),
           offsetof(WideRecoveryID, record));
}
""".replace("RecoveryID", "Recovery" + index))

source = emitted("finish-recovery-buffer")
index = re.search(rb"} BufferRecovery(\d+);", source)[1].decode()
measure(source, r"""
#undef main
#include <assert.h>
#include <stdio.h>
int main(void) {
    uint8_t data[] = "data", saved[] = "saved";
    BufferRecoveryID result = {.buffer={saved, 5, 5}, .second=SIZE_MAX,
                               .record={7, {data, 4, 4}}};
    assert(result.buffer.data == saved && result.buffer.len == 5);
    assert(result.buffer.capacity == 5 && result.second == SIZE_MAX);
    assert(result.record.f0 == 7 && result.record.f1.data == data);
    assert(result.record.f1.len == 4 && result.record.f1.capacity == 4);
    printf("buffer and retry %zu, separate results %zu, work %zu, reason %zu, ticket %zu\n",
           sizeof(result), sizeof(BufferResult) + sizeof(RecoveryID),
           offsetof(BufferRecoveryID, buffer), offsetof(BufferRecoveryID, second),
           offsetof(BufferRecoveryID, record));
}
""".replace("RecoveryID", "Recovery" + index))

source = emitted("recovery-storage")
index = re.search(rb"} Recovery(\d+);", source)[1].decode()
measure(source, r"""
#undef main
#include <assert.h>
#include <stdio.h>
int main(void) {
    typedef struct { uint32_t error; size_t value; RID record; } ScalarOnly;
    typedef struct { uint32_t error; Buffer buffer; size_t value; RID record; } Separate;
    uint8_t bytes[] = "data";
    RecoveryID success = {.buffer={bytes, 4, 4}};
    RecoveryID failure = {.error=1, .value=SIZE_MAX, .record={{bytes, 4, 4}}};
    assert(success.buffer.data == bytes && success.buffer.capacity == 4);
    assert(failure.record.f0.data == bytes && failure.value == SIZE_MAX);
    assert(sizeof(success) == sizeof(ScalarOnly));
    printf("alternative owners %zu, scalar only %zu, separate slots %zu\n",
           sizeof(success), sizeof(ScalarOnly), sizeof(Separate));
}
""".replace("RID", "R" + index).replace("RecoveryID", "Recovery" + index))
