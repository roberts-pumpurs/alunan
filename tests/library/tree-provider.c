#define _GNU_SOURCE
#include <assert.h>
#include <fcntl.h>
#include <stdio.h>
#include <sys/stat.h>
#include "../../src/adr_0039_native_backend/runtime.c"
#include "../../src/adr_0071_host_environments/managed.c"

#define LIST(n, code) ((Result){.error = 1, .variant = n, .value = code})
#define ListError_Open(code) LIST(1, code)
#define ListError_Read(code) LIST(2, code)
#define ListError_Full LIST(0, 2)
#define ListError_Close(code) LIST(4, code)
#define ListError_OpenClose(code) LIST(5, code)
#define ListError_ReadClose(code) LIST(6, code)
#define ListError_FullClose(code) LIST(7, code)
#include "../../src/adr_0071_host_environments/list.c"

#include "../../src/adr_0071_host_environments/native.c"
static enum {
  NORMAL, DELETE, VANISH, SWAP, INSPECT, DESCEND, CURSOR, READ, CANCEL, INTERRUPT, ALLOC
} fault;
static int fail_close, live;

static int inspect_entry(int fd, const char *name, struct stat *info, int flags) {
  if (fault == INTERRUPT) {
    atomic_store(&stopping, 1);
    errno = EINTR;
    return -1;
  }
  if (fault == DELETE)
    assert(!unlinkat(fd, name, 0));
  if (fault == INSPECT) {
    errno = EIO;
    return -1;
  }
  return fstatat(fd, name, info, flags);
}

static int open_child(int fd, const char *name, int flags) {
  if (fault == VANISH || fault == SWAP) {
    assert(!renameat(fd, name, fd, "saved"));
    if (fault == SWAP)
      assert(!symlinkat("saved", fd, name));
  }
  if (fault == DESCEND) {
    errno = EMFILE;
    return -1;
  }
  return openat(fd, name, flags);
}

static DIR *take_cursor(int fd) {
  if (fault == CURSOR) {
    errno = ENOMEM;
    return NULL;
  }
  return fdopendir(fd);
}

static struct dirent *next_entry(DIR *cursor) {
  if (fault == READ) {
    errno = EIO;
    return NULL;
  }
  if (fault == CANCEL)
    atomic_store(&stopping, 1);
  return readdir(cursor);
}

static int released(int status) {
  assert(!status);
  if (fail_close) {
    errno = EINTR;
    return -1;
  }
  return 0;
}

static void *allocate(size_t size) {
  if (fault == ALLOC)
    return NULL;
  live++;
  return malloc(size);
}

static void release_level(void *p) {
  if (p)
    live--;
  free(p);
}

#define malloc allocate
#define free release_level
#define close(fd) released(close(fd))
#define closedir(dir) released(closedir(dir))
#define readdir next_entry
#define fdopendir take_cursor
#define openat open_child
#define fstatat inspect_entry
#include "../../src/adr_0071_host_environments/walk.c"
#undef close

static int slots[6];

static void recovered(void) {
  assert(!live);
  for (size_t i = 0; i < sizeof slots / sizeof *slots; i++)
    assert(fcntl(slots[i], F_GETFD) < 0 && errno == EBADF);
  fault = NORMAL;
  fail_close = 0;
  atomic_store(&stopping, 0);
}

static void expect(Result got, Result want) {
  assert(got.error == want.error && got.variant == want.variant &&
         got.value == want.value);
  recovered();
}

static size_t begin(void) {
  Result result = FsInspect_beginTree(NULL);
  assert(!result.error && result.value);
  return result.value;
}

static uint8_t bytes[64];

static Result next(size_t cursor, size_t capacity) {
  memset(bytes, 0xff, sizeof bytes);
  return FsInspect_nextTree(NULL, cursor, (Array){bytes, capacity});
}

static void entry(size_t cursor, uint8_t kind, const char *path) {
  size_t n = 1 + strlen(path);
  Result result = next(cursor, n);
  assert(!result.error && result.value == n);
  assert(bytes[0] == kind && !memcmp(bytes + 1, path, n - 1));
  assert(bytes[n] == 0xff);
}

static size_t below_a(void) {
  size_t cursor = begin();
  entry(cursor, 1, "a");
  return cursor;
}

static size_t below_b(void) {
  size_t cursor = below_a();
  entry(cursor, 1, "a/b");
  return cursor;
}

int main(void) {
  for (size_t i = 0; i < sizeof slots / sizeof *slots; i++) {
    slots[i] = open(".", O_RDONLY);
    assert(slots[i] >= 0);
  }
  for (size_t i = 0; i < sizeof slots / sizeof *slots; i++)
    assert(!close(slots[i]));
  list_root = "missing";
  expect(FsInspect_beginTree(NULL), ListError_Open(ENOENT));
  list_root = "tree";
  fault = ALLOC;
  expect(FsInspect_beginTree(NULL), ListError_Open(ENOMEM));
  fault = CURSOR;
  fail_close = 1;
  expect(FsInspect_beginTree(NULL), ListError_OpenClose(ENOMEM));

  size_t cursor = below_b();
  size_t other = below_b();
  Result early = FsInspect_endTree(NULL, other);
  assert(!early.error && !early.value);
  entry(cursor, 2, "a/b/leaf");
  expect(next(cursor, 0), (Result){0});
  expect(next(begin(), 0), ListError_Full);
  expect(next(below_b(), 8), ListError_Full);
  expect(FsInspect_endTree(NULL, below_b()), (Result){0});

  atomic_store(&stopping, 1);
  expect(FsInspect_beginTree(NULL), ListError_Read(ECANCELED));
  cursor = below_b();
  atomic_store(&stopping, 1);
  expect(next(cursor, 64), ListError_Read(ECANCELED));
  cursor = below_b();
  fault = CANCEL;
  expect(next(cursor, 64), ListError_Read(ECANCELED));
  cursor = below_a();
  fault = INTERRUPT;
  expect(next(cursor, 64), ListError_Read(ECANCELED));
  cursor = below_b();
  fail_close = 1;
  atomic_store(&stopping, 1);
  expect(next(cursor, 64), ListError_ReadClose(ECANCELED));

  for (int fail = 0; fail <= 1; fail++) {
    cursor = below_b();
    fail_close = fail;
    fault = INSPECT;
    expect(next(cursor, 64), fail ? ListError_ReadClose(EIO) : ListError_Read(EIO));
    cursor = below_a();
    fail_close = fail;
    fault = DESCEND;
    expect(next(cursor, 64), fail ? ListError_OpenClose(EMFILE) : ListError_Open(EMFILE));
    cursor = below_a();
    fail_close = fail;
    fault = CURSOR;
    expect(next(cursor, 64), fail ? ListError_OpenClose(ENOMEM) : ListError_Open(ENOMEM));
  }
  cursor = below_b();
  fault = READ;
  expect(next(cursor, 64), ListError_Read(EIO));
  cursor = below_a();
  fault = ALLOC;
  expect(next(cursor, 64), ListError_Open(ENOMEM));
  cursor = below_b();
  fail_close = 1;
  expect(next(cursor, 8), ListError_FullClose(EINTR));
  cursor = below_b();
  fail_close = 1;
  expect(FsInspect_endTree(NULL, cursor), ListError_Close(EINTR));
  cursor = below_b();
  entry(cursor, 2, "a/b/leaf");
  fail_close = 1;
  expect(next(cursor, 64), ListError_Close(EINTR));

  cursor = below_a();
  fault = SWAP;
  Result swapped = next(cursor, 64);
  assert(swapped.value == ENOTDIR || swapped.value == ELOOP);
  expect(swapped, ListError_Open(swapped.value));
  assert(!unlink("tree/a/b") && !rename("tree/a/saved", "tree/a/b"));
  cursor = below_b();
  fault = DELETE;
  entry(cursor, 4, "a/b/leaf");
  expect(FsInspect_endTree(NULL, cursor), (Result){0});
  cursor = below_a();
  fault = VANISH;
  entry(cursor, 4, "a/b");
  expect(FsInspect_endTree(NULL, cursor), (Result){0});
  assert(!rmdir("tree/a/saved"));
  assert(!symlink("..", "tree/a/back"));
  cursor = below_a();
  entry(cursor, 3, "a/back");
  expect(next(cursor, 64), (Result){0});
  assert(!unlink("tree/a/back") && !mkfifo("tree/a/pipe", 0600));
  cursor = below_a();
  entry(cursor, 5, "a/pipe");
  expect(next(cursor, 64), (Result){0});

  assert(!unlink("tree/a/pipe"));
  assert(!mkdir("tree/a/one", 0700) && !mkdir("tree/a/two", 0700));
  assert(!mkfifo("tree/a/one/a\nb", 0600) && !mkfifo("tree/a/two/leaf", 0600));
  cursor = below_a();
  Result first = next(cursor, 64);
  assert(!first.error && first.value == 6 && bytes[0] == 1);
  if (!memcmp(bytes + 1, "a/one", 5)) {
    entry(cursor, 5, "a/one/a\nb");
    entry(cursor, 1, "a/two");
    entry(cursor, 5, "a/two/leaf");
  } else {
    assert(!memcmp(bytes + 1, "a/two", 5));
    entry(cursor, 5, "a/two/leaf");
    entry(cursor, 1, "a/one");
    entry(cursor, 5, "a/one/a\nb");
  }
  expect(next(cursor, 64), (Result){0});
}
