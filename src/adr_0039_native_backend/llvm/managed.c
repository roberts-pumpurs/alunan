#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include "../runtime.c"
#include "../../adr_0071_host_environments/managed.c"

// The application supplies the reachable services and its enum tags at link time.
extern const uint64_t alu_managed_publish, alu_managed_list, alu_managed_walk;
extern const uint64_t alu_tag_PublishError, alu_tag_PublishCleanup, alu_tag_ListError;

// Payload variants start at one. Fieldless variants store their zero-based
// index in the value word and leave the header variant at zero.
enum {
  PublishCleanup_Clean,
  PublishCleanup_File,
  PublishCleanup_Temporary,
  PublishCleanup_FileTemporary,
  PublishCleanup_Directory,
  PublishCleanup_FileDirectory,
  PublishCleanup_TemporaryDirectory,
  PublishCleanup_FileTemporaryDirectory
};

static WideResult publish_error(uint16_t variant, int error) {
  return (WideResult){.variant = variant, .error = alu_tag_PublishError,
                      .next_cause = alu_tag_PublishCleanup, .value = error};
}

#define PublishError_Destination(n) publish_error(1, n)
#define PublishError_Create(n) publish_error(2, n)
#define PublishError_Write(n) publish_error(3, n)
#define PublishError_Sync(n) publish_error(4, n)
#define PublishError_Close(n) publish_error(5, n)
#define PublishError_Rename(n) publish_error(6, n)
#define PublishError_UnknownProgress(n) publish_error(7, n)
#define PublishError_Published(n) publish_error(8, n)
#define PublishError_PublishedClose(n) publish_error(9, n)
#include "../../adr_0071_host_environments/publish.c"

static Result list_error(uint16_t variant, int error) {
  return (Result){.variant = variant, .error = alu_tag_ListError, .value = error};
}

#define ListError_Open(n) list_error(1, n)
#define ListError_Read(n) list_error(2, n)
#define ListError_Full list_error(0, 2)
#define ListError_Close(n) list_error(4, n)
#define ListError_OpenClose(n) list_error(5, n)
#define ListError_ReadClose(n) list_error(6, n)
#define ListError_FullClose(n) list_error(7, n)
#include "../../adr_0071_host_environments/list.c"

// Tree traversal and Threads.stopping must observe the same signal handler.
extern _Atomic int *alu_platform_stopping(void);
#define stopping (*alu_platform_stopping())
#include "../../adr_0071_host_environments/walk.c"
#undef stopping

void alu_managed_prepare(uint64_t *out) {
  *out = (alu_managed_publish && !publication_grant()) ||
         (alu_managed_list && !list_grant()) ||
         (alu_managed_walk && !walk_grant());
}

void alu_managed_finish(uint64_t *out) { *out = 0; }

_Static_assert(sizeof(Result) == 2 * sizeof(uint64_t), "LLVM result slots");
_Static_assert(sizeof(WideResult) == 3 * sizeof(uint64_t), "LLVM wide result slots");

static Bytes bytes(uint64_t *slot) {
  return (Bytes){(const uint8_t *)slot[0], slot[1]};
}

static Array array(uint64_t *slot) {
  return (Array){(uint8_t *)slot[0], slot[1]};
}

void alu_FsOpenWrite_replace(uint64_t *out, void *ctx, uint64_t *name,
                             uint64_t *data) {
  WideResult result = FsOpenWrite_replace(ctx, bytes(name), bytes(data));
  memcpy(out, &result, sizeof result);
}

void alu_FsList_entries(uint64_t *out, void *ctx, uint64_t *dest) {
  Result result = FsList_entries(ctx, array(dest));
  memcpy(out, &result, sizeof result);
}

void alu_FsInspect_walk(uint64_t *out, void *ctx, uint64_t *dest) {
  Result result = FsInspect_walk(ctx, array(dest));
  memcpy(out, &result, sizeof result);
}

void alu_FsInspect_beginTree(uint64_t *out, void *ctx) {
  Result result = FsInspect_beginTree(ctx);
  memcpy(out, &result, sizeof result);
}

void alu_FsInspect_nextTree(uint64_t *out, void *ctx, uint64_t *cursor,
                            uint64_t *dest) {
  Result result = FsInspect_nextTree(ctx, *cursor, array(dest));
  memcpy(out, &result, sizeof result);
}

void alu_FsInspect_endTree(uint64_t *out, void *ctx, uint64_t *cursor) {
  Result result = FsInspect_endTree(ctx, *cursor);
  memcpy(out, &result, sizeof result);
}
