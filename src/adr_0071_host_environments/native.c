#include <sys/random.h>
#ifdef __linux__
#include <sched.h>
#endif
// Service declarations are included only after provider selection.
#include <fcntl.h>
#include <limits.h>
#include <poll.h>
#include <stdatomic.h>
#include <stdio.h>
#include <time.h>
#ifdef ALU_EXTERNAL_STOPPING
extern _Atomic int *alu_platform_stopping(void);
#define stopping (*alu_platform_stopping())
#elif defined(__linux__) && defined(__x86_64__)
// A writable ELF segment with no file bytes trips Rosetta's loader.
// Keep one file-backed word even when the caller uses only clocks or
// streams. Leave the large worker arrays in BSS.
static _Atomic int stopping __attribute__((used, retain, section(".data")));
#else
static _Atomic int stopping;
#endif
static void request_stop(int sig) {
  (void)sig;
  atomic_store(&stopping, 1);
}
static _Bool Threads_stopping(void *ctx) { return atomic_load(&stopping); }
static size_t Threads_count(void *ctx) {
#ifdef __linux__
  cpu_set_t local;
  if (!sched_getaffinity(0, sizeof local, &local))
    return CPU_COUNT(&local);
  // The kernel needs room for its highest CPU ID, even for a sparse mask.
  int error = errno;
  for (size_t bits = CPU_SETSIZE * 2; error == EINVAL && bits <= INT_MAX;
       bits *= 2) {
    size_t bytes = CPU_ALLOC_SIZE(bits);
    cpu_set_t *mask = CPU_ALLOC(bits);
    if (!mask)
      return 0;
    int rc = sched_getaffinity(0, bytes, mask);
    error = errno;
    size_t count = rc ? 0 : CPU_COUNT_S(bytes, mask);
    CPU_FREE(mask);
    if (!rc)
      return count;
  }
  return 0;
#else
  long n = sysconf(_SC_NPROCESSORS_ONLN);
  return n > 0 ? (size_t)n : 0;
#endif
}
static _Atomic _Bool invalid_output, invalid_diagnostics;
static Result standard_write(Writer *writer, _Atomic _Bool *invalid, Bytes src,
                             _Bool line) {
  if (!line && !src.len)
    return (Result){0};
  if (atomic_load(invalid))
    return (Result){.error = WRITE_ERROR, .value = IO_BINDING};
  Result r = line ? writer->call(writer->context, src)
                  : write_prefix(*(int *)writer->context, src);
  if (r.error && r.value == IO_BINDING)
    atomic_store(invalid, 1);
  return r;
}
static Result Stdout_line(void *ctx, Bytes src) {
  return standard_write(&output, &invalid_output, src, 1);
}
static Result Stdout_write(void *ctx, Bytes src) {
  return standard_write(&output, &invalid_output, src, 0);
}
static Result Stderr_line(void *ctx, Bytes src) {
  return standard_write(&diagnostics, &invalid_diagnostics, src, 1);
}
static Result Stderr_write(void *ctx, Bytes src) {
  return standard_write(&diagnostics, &invalid_diagnostics, src, 0);
}
#ifdef ALU_NETWORK
static int socket_ready(int fd, short events, int64_t until);
static void fair_turn(void);
#endif
static Result write_when_ready(Writer *writer, _Atomic _Bool *invalid, Bytes src) {
  if (!src.len)
    return (Result){0};
  int fd = *(int *)writer->context;
  for (;;) {
#ifdef ALU_NETWORK
    fair_turn();
#endif
    Result r = standard_write(writer, invalid, src, 0);
    if (!r.error || r.value != EAGAIN)
      return r;
    // Another writer may use the space before this task resumes.
#ifdef ALU_NETWORK
    if (!socket_ready(fd, POLLOUT, 0))
      return (Result){.error = WRITE_ERROR, .value = errno};
#else
    struct pollfd p = {fd, POLLOUT, 0};
    if (poll(&p, 1, -1) < 0 && errno != EINTR)
      return (Result){.error = WRITE_ERROR, .value = errno};
#endif
  }
}
static Result Stdout_writeWhenReady(void *ctx, Bytes src) {
  return write_when_ready(&output, &invalid_output, src);
}
static Result Stderr_writeWhenReady(void *ctx, Bytes src) {
  return write_when_ready(&diagnostics, &invalid_diagnostics, src);
}
#ifdef ALU_RandomError
#ifdef __linux__
static _Atomic _Bool invalid_entropy;
#endif
static Result Entropy_fill(void *ctx, Array dest) {
  if (dest.len > 256)
    return RandomError_Range;
  if (!dest.len)
    return (Result){0};
#ifdef __linux__
  if (atomic_load(&invalid_entropy))
    return RandomError_BindingError;
  ssize_t n = getrandom(dest.data, dest.len, 0);
  if (n >= 0) {
    if ((size_t)n == dest.len)
      return (Result){0};
    atomic_store(&invalid_entropy, 1);
    return RandomError_BindingError;
  }
#else
  if (getentropy(dest.data, dest.len) == 0)
    return (Result){0};
#endif
  if (errno == EPERM || errno == EACCES)
    return RandomError_Denied;
  if (errno == ENOSYS)
    return RandomError_Unsupported;
  return RandomError_Io(errno);
}
#endif
#if defined(WallNowResult) || defined(MonoNowResult)
static Result sample_clock(clockid_t clock, struct timespec *t) {
  if (clock_gettime(clock, t)) {
    if (errno == EPERM || errno == EACCES)
      return ClockError_Denied;
    if (errno == EINVAL || errno == ENOSYS)
      return ClockError_Unsupported;
    return ClockError_Io(errno);
  }
  if (t->tv_nsec < 0 || t->tv_nsec >= 1000000000)
    return ClockError_BindingError;
  return (Result){0};
}
#endif
#ifdef MonoNowResult
static MonoNowResult MonoNow_now(void *ctx) {
  struct timespec t;
  Result e = sample_clock(CLOCK_MONOTONIC, &t);
  if (e.error)
    return MonoNow_failed(e);
  if (t.tv_sec < 0 ||
      (uint64_t)t.tv_sec > (UINT64_MAX - (uint64_t)t.tv_nsec) / 1000000000)
    return MonoNow_failed(ClockError_Range);
  return (MonoNowResult){
      .record = {(uint64_t)t.tv_sec * 1000000000 + (uint64_t)t.tv_nsec}};
}
#endif
#ifdef WallNowResult
static WallNowResult WallNow_now(void *ctx) {
  _Static_assert(sizeof(time_t) == sizeof(int64_t) && (time_t)-1 < 0,
                 "expected signed 64-bit time_t");
  struct timespec t;
  Result e = sample_clock(CLOCK_REALTIME, &t);
  if (e.error)
    return WallNow_failed(e);
  return (WallNowResult){.record = {t.tv_sec, (uint32_t)t.tv_nsec}};
}
#endif

#if defined(ALU_PARALLEL) || defined(ALU_SINGLE_WORKER) || defined(ALU_SPLIT_WORKERS)
#include <pthread.h>
static int worker_stack(pthread_attr_t *attr) {
  if (pthread_attr_init(attr))
    return 0;
  if (pthread_attr_setstacksize(attr, 8 * 1024 * 1024)) {
    pthread_attr_destroy(attr);
    return 0;
  }
  return 1;
}
#endif

#ifdef ALU_SINGLE_WORKER
static int start_and_join(void *(*run)(void *), void *job) {
  pthread_t thread;
  pthread_attr_t attr;
  if (!worker_stack(&attr))
    return 0;
  int failed = pthread_create(&thread, &attr, run, job);
  pthread_attr_destroy(&attr);
  if (failed)
    return 0;
  if (pthread_join(thread, NULL))
    abort();
  return 1;
}

typedef struct {
  void *context;
  intptr_t (*invoke)(void *, Bytes);
  Bytes data;
  intptr_t status;
} ByteJob;
static void *run_bytes(void *ptr) {
  ByteJob *job = ptr;
  job->status = job->invoke(job->context, job->data);
  return NULL;
}
static intptr_t consume_worker(void *ptr, Bytes data) {
  ByteJob *job = ptr;
  job->data = data;
  return start_and_join(run_bytes, job) ? job->status : 2;
}

typedef struct {
  void *context;
  intptr_t (*invoke)(void *, Array);
  Array data;
  intptr_t status;
} MutableByteJob;
static void *run_mutable_bytes(void *ptr) {
  MutableByteJob *job = ptr;
  job->status = job->invoke(job->context, job->data);
  return NULL;
}
static intptr_t mutate_worker(void *ptr, Array data) {
  MutableByteJob *job = ptr;
  job->data = data;
  return start_and_join(run_mutable_bytes, job) ? job->status : 2;
}
#endif

#if defined(ALU_PARALLEL) || defined(ALU_SPLIT_WORKERS)
// The gate prevents partial startup from entering any user callback.
typedef intptr_t (*Worker)(void *, size_t, size_t);
typedef struct {
  pthread_mutex_t lock;
  _Bool ready;
} Gate;
typedef struct {
  pthread_t thread;
  Worker invoke;
  void *context;
  size_t index, count;
  Gate *gate;
  intptr_t status;
  // Equal thread signals share one entry until the receiver takes it.
  size_t signals[256], head, length;
  int *waiting;
  _Bool finished;
} Job;
static _Thread_local Job *local_job;

// All jobs stay allocated until the last join. The gate serializes delivery,
// registration and retirement. Only the receiver removes a word.
static _Bool Threads_post(void *ctx, size_t worker, size_t word) {
  Job *self = local_job;
  if (!self || worker >= self->count || !word)
    return 0;
  Job *dest = self - self->index + worker;
  if (pthread_mutex_lock(&self->gate->lock))
    abort();
  size_t capacity = sizeof dest->signals / sizeof *dest->signals;
  _Bool accepted = !atomic_load(&stopping) && !dest->finished;
  if (accepted) {
    size_t i = 0;
    while (i < dest->length && dest->signals[(dest->head + i) % capacity] != word)
      i++;
    if (i == dest->length) {
      accepted = i < capacity;
      if (accepted) {
        dest->signals[(dest->head + i) % capacity] = word;
        dest->length++;
        // Exactly one byte per armed wait. The receiver cannot close
        // either end while we hold the gate, and the pipe starts empty.
        if (dest->waiting) {
          ssize_t n;
          do {
            n = write(*dest->waiting, "!", 1);
          } while (n < 0 && errno == EINTR);
          if (n != 1)
            abort();
          dest->waiting = NULL;
        }
      }
    }
  }
  if (pthread_mutex_unlock(&self->gate->lock))
    abort();
  return accepted;
}

// The caller reserves one extra poll slot. Checking the queue and arming
// the pipe under the same lock closes the check-to-sleep race.
static int poll_worker(struct pollfd *fds, nfds_t count, int timeout) {
  Job *self = local_job;
  if (!self || !timeout)
    return poll(fds, count, timeout);
  int channel[2];
  if (pipe(channel))
    return -1;
  if (pthread_mutex_lock(&self->gate->lock))
    abort();
  if (self->length || atomic_load(&stopping))
    timeout = 0;
  else
    self->waiting = &channel[1];
  if (pthread_mutex_unlock(&self->gate->lock))
    abort();
  fds[count] = (struct pollfd){channel[0], POLLIN, 0};
  int result = poll(fds, count + 1, timeout);
  int error = errno;
  if (pthread_mutex_lock(&self->gate->lock))
    abort();
  self->waiting = NULL;
  if (pthread_mutex_unlock(&self->gate->lock))
    abort();
  int failed = close(channel[0]);
  if (close(channel[1]) || failed)
    return -1;
  errno = error;
  return result;
}

static size_t Threads_receiveWord(void *ctx, uint32_t milliseconds) {
  Job *self = local_job;
  if (!self)
    return 0;
  struct pollfd fd;
  if (milliseconds && poll_worker(&fd, 0, milliseconds > 100 ? 100 : (int)milliseconds) < 0 &&
      errno != EINTR)
    atomic_store(&stopping, 1);
  if (pthread_mutex_lock(&self->gate->lock))
    abort();
  size_t word = 0;
  if (self->length) {
    word = self->signals[self->head];
    self->head = (self->head + 1) % (sizeof self->signals / sizeof *self->signals);
    self->length--;
  }
  if (pthread_mutex_unlock(&self->gate->lock))
    abort();
  return word;
}
static void *run_job(void *ptr) {
  Job *job = ptr;
  if (pthread_mutex_lock(&job->gate->lock))
    abort();
  _Bool ready = job->gate->ready;
  if (pthread_mutex_unlock(&job->gate->lock))
    abort();
  if (ready) {
    local_job = job;
    job->status = job->invoke(job->context, job->index, job->count);
    local_job = NULL;
    if (pthread_mutex_lock(&job->gate->lock))
      abort();
    job->finished = 1;
    if (pthread_mutex_unlock(&job->gate->lock))
      abort();
    if (job->status)
      atomic_store(&stopping, 1);
  }
  return NULL;
}
static intptr_t run_group(Job *jobs, size_t count, void *context, Worker invoke) {
  size_t started = 0;
  pthread_attr_t attr;
  if (!worker_stack(&attr))
    return 2;
  Gate gate = {.lock = PTHREAD_MUTEX_INITIALIZER};
  if (pthread_mutex_lock(&gate.lock)) {
    pthread_mutex_destroy(&gate.lock);
    pthread_attr_destroy(&attr);
    return 2;
  }
  for (; started < count; started++) {
    Job *job = &jobs[started];
    *job = (Job){.invoke = invoke,
                 .context = context,
                 .index = started,
                 .count = count,
                 .gate = &gate};
    if (pthread_create(&job->thread, &attr, run_job, job))
      break;
  }
  pthread_attr_destroy(&attr);
  gate.ready = started == count;
  if (pthread_mutex_unlock(&gate.lock))
    abort();
  intptr_t status = started == count ? 0 : 2;
  for (size_t i = 0; i < started; i++) {
    if (pthread_join(jobs[i].thread, NULL))
      abort();
    if (!status)
      status = jobs[i].status;
  }
  pthread_mutex_destroy(&gate.lock);
  return status;
}
#endif

#ifdef ALU_PARALLEL
static intptr_t run_sized_group(size_t count, void *context, Worker invoke) {
  if (!count)
    return 2;
  Job *jobs = calloc(count, sizeof *jobs);
  if (!jobs)
    return 2;
  intptr_t status = run_group(jobs, count, context, invoke);
  free(jobs);
  return status;
}
static intptr_t run_parallel(void *context, Worker invoke) {
  return run_sized_group(Threads_count(NULL), context, invoke);
}
#endif

#ifdef ALU_PARTITION_WORKERS
typedef struct {
  void *context;
  intptr_t (*invoke)(void *, size_t, Array);
  Array data;
} PartitionJob;
static intptr_t run_partition(void *ptr, size_t index, size_t count) {
  PartitionJob *job = ptr;
  size_t width = job->data.len / count;
  size_t extra = job->data.len % count;
  size_t start = index * width + (index < extra ? index : extra);
  Array part = {job->data.data + start, width + (index < extra)};
  return job->invoke(job->context, index, part);
}
static intptr_t partition_workers(void *ptr, size_t count, Array data) {
  PartitionJob *job = ptr;
  job->data = data;
  return run_sized_group(count, job, run_partition);
}
#endif

#ifdef ALU_CUT_WORKERS
typedef struct {
  void *context;
  intptr_t (*invoke)(void *, size_t, Array);
  WorkerCuts cuts;
  Array data;
} CutJob;
static size_t cut_at(WorkerCuts cuts, size_t index) {
  // A sequence in a fixed arena can start at any byte offset.
  WorkerCut cut;
  memcpy(&cut, (const uint8_t *)cuts.data + index * sizeof cut, sizeof cut);
  return cut.f0;
}
static intptr_t run_cut(void *ptr, size_t index, size_t count) {
  CutJob *job = ptr;
  size_t start = index ? cut_at(job->cuts, index - 1) : 0;
  size_t end = index < job->cuts.len ? cut_at(job->cuts, index) : job->data.len;
  Array part = {job->data.data + start, end - start};
  return job->invoke(job->context, index, part);
}
static intptr_t cut_workers(void *ptr, size_t count, Array data) {
  CutJob *job = ptr;
  job->data = data;
  return run_sized_group(count, job, run_cut);
}
#endif

#ifdef ALU_SPLIT_WORKERS
typedef struct {
  void *context;
  intptr_t (*invoke)(void *, size_t, Array);
  Array parts[2];
} SplitJob;
static intptr_t run_part(void *ptr, size_t index, size_t count) {
  SplitJob *job = ptr;
  return job->invoke(job->context, index, job->parts[index]);
}
static intptr_t split_workers(void *ptr, size_t at, Array data) {
  if (at > data.len)
    return 2;
  SplitJob *job = ptr;
  job->parts[0] = (Array){data.data, at};
  job->parts[1] = (Array){data.data + at, data.len - at};
  Job jobs[2];
  return run_group(jobs, 2, job, run_part);
}
#endif
