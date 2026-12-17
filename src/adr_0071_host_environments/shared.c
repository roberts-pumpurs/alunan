#include <sys/shm.h>

static struct {
  const uint8_t *base;
  size_t start, length;
} shared;

static int detach_shared(void) { return shmdt(shared.base); }

static int shared_range(int id, size_t start, size_t length) {
  struct shmid_ds info;
  return !shmctl(id, IPC_STAT, &info) && start <= info.shm_segsz &&
         length <= info.shm_segsz - start;
}

static int shared_number(const char **text, char delimiter, size_t *value) {
  if (**text < '0' || **text > '9')
    return 0;
  char *end;
  errno = 0;
  *value = strtoul(*text, &end, 10);
  if (errno || *end != delimiter)
    return 0;
  *text = end + 1;
  return 1;
}

static int attach_shared(void) {
  const char *inspect = getenv("ALUNAN_SHARED_INSPECT");
  const char *attach = getenv("ALUNAN_SHARED_ATTACH");
  const char *read = getenv("ALUNAN_SHARED_READ");
  if (!inspect || !attach || !read || strcmp(inspect, attach) ||
      strncmp(attach, "sysv:", 5))
    return 0;
  size_t prefix = strlen(attach);
  if (strncmp(read, attach, prefix) || read[prefix] != ':')
    return 0;
  attach += 5;
  read += prefix + 1;
  size_t id, start, length;
  if (!shared_number(&attach, 0, &id) || id > INT_MAX ||
      !shared_number(&read, ':', &start) || !shared_number(&read, 0, &length) ||
      !length)
    return 0;

  shared.base = shmat((int)id, NULL, SHM_RDONLY);
  if (shared.base == (void *)-1)
    return 0;
  // Inspect while the attachment pins the fixed-size segment.
  if (!shared.base || !shared_range((int)id, start, length)) {
    detach_shared();
    return 0;
  }
  shared.start = start;
  shared.length = length;
  return 1;
}

static Result SharedRead_byte(void *ctx, size_t offset) {
  if (atomic_load(&stopping))
    return SharedError_Cancelled;
  if (offset >= shared.length)
    return SharedError_Range;
  const uint8_t *p = shared.base + shared.start + offset;
  return (Result){.value = __atomic_load_n(p, __ATOMIC_RELAXED)};
}
