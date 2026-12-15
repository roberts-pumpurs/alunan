"""Measure the generated result layouts and force simultaneous use of both fields."""

from pathlib import Path
import subprocess
import tempfile

source = subprocess.check_output(
    ["target/debug/alunan", "dump-c", "tests/programs/finish-owned.alu"]
)
probe = r"""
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
"""
with tempfile.TemporaryDirectory() as folder:
    exe = Path(folder) / "probe"
    subprocess.run(
        ["xcrun", "clang", "-O2", "-std=c11", "-x", "c", "-", "-o", exe],
        input=b"#include <stddef.h>\n#define main guest_main\n" + source + probe.encode(),
        check=True,
    )
    subprocess.run([exe], check=True)
