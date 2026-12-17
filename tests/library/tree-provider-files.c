#define _GNU_SOURCE
#include <assert.h>
#include <fcntl.h>
#include <limits.h>
#include "../../src/adr_0039_native_backend/runtime.c"
#include "../../src/adr_0039_native_backend/directory.c"

#define ALU_FILE_READ read_regular
#define ALU_FILE_APPEND append_regular
#define ALU_FILE_PREFIX append_prefix
#define ALU_FILE_SYNC sync_regular
#include "../../src/adr_0071_host_environments/files.c"

#define NAME(s) ((Bytes){(const uint8_t *)(s), sizeof(s) - 1})

int main(void) {
  int root = directory_grant("ALUNAN_DIR_READ");
  assert(root >= 0);
  OwnedFile file;
  assert(!grant_read(&root, NAME("a/b/leaf"), &file));
  uint8_t byte;
  Result r = file.reader.call(file.reader.context, (Array){&byte, 1});
  assert(!r.error && r.value == 1 && byte == 'x');
  assert(!file.close(file.reader.context));

  Bytes denied[] = {
      NAME(""), NAME("/a/b/leaf"), NAME("a//b/leaf"), NAME("a/b/leaf/"),
      NAME("a/b/leaf\0suffix"), NAME("a/./b/leaf"), NAME("a/b/../b/leaf"),
      NAME("a/link/leaf"),
      NAME("a/b/alias"), NAME("a/b"),
  };
  for (size_t i = 0; i < sizeof denied / sizeof *denied; i++)
    assert(grant_read(&root, denied[i], &file));
  assert(!grant_read(&root, NAME("a/.hidden/leaf"), &file));
  assert(!file.close(file.reader.context));
  assert(!grant_read(&root, NAME("a/b/.leaf"), &file));
  assert(!file.close(file.reader.context));
  assert(grant_append(&root, NAME("a/.hidden"), &file));
  assert(grant_append(&root, NAME("a/b/leaf"), &file));
  assert(!grant_append(&root, NAME("a/log"), &file));
  assert(!file.close(file.writer.context));
  assert(!close(root));
}
