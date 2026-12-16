#include <sys/random.h>
#ifdef __linux__
#include <sched.h>
#endif
// Service declarations are included only after provider selection.
#include <fcntl.h>
#include <limits.h>
#include <stdatomic.h>
#include <stdio.h>
#include <time.h>
#if defined(__linux__) && defined(__x86_64__)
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
  cpu_set_t allowed;
  if (sched_getaffinity(0, sizeof allowed, &allowed))
    return 0;
  return CPU_COUNT(&allowed);
#else
  long n = sysconf(_SC_NPROCESSORS_ONLN);
  return n > 0 ? (size_t)n : 0;
#endif
}
static _Atomic _Bool invalid_output;
static Result output_result(Result r) {
  if (r.error && r.value == IO_BINDING)
    atomic_store(&invalid_output, 1);
  return r;
}
static Result Stdout_line(void *ctx, Bytes src) {
  if (atomic_load(&invalid_output))
    return (Result){.error = WRITE_ERROR, .value = IO_BINDING};
  return output_result(write_line(&output_fd, src));
}
static Result Stdout_write(void *ctx, Bytes src) {
  if (!src.len)
    return (Result){0};
  if (atomic_load(&invalid_output))
    return (Result){.error = WRITE_ERROR, .value = IO_BINDING};
  return output_result(write_prefix(STDOUT_FILENO, src));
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

#ifdef ALU_PARALLEL
#include <pthread.h>
// The gate prevents partial startup from entering any user callback.
typedef intptr_t (*Worker)(void *, size_t, size_t);
typedef struct {
  Worker invoke;
  void *context;
  size_t index, count;
  _Atomic int *gate;
  intptr_t status;
} Job;
static void *run_job(void *ptr) {
  Job *job = ptr;
  int state;
  while (!(state = atomic_load(job->gate)))
    sched_yield();
  if (state > 0) {
    job->status = job->invoke(job->context, job->index, job->count);
    if (job->status)
      atomic_store(&stopping, 1);
  }
  return NULL;
}
static intptr_t run_parallel(void *context, Worker invoke) {
  size_t count = Threads_count(NULL), started = 0;
  if (!count || count > 1024)
    return 2;
  pthread_t threads[1024];
  Job jobs[1024];
  pthread_attr_t attr;
  if (pthread_attr_init(&attr))
    return 2;
  if (pthread_attr_setstacksize(&attr, 8 * 1024 * 1024)) {
    pthread_attr_destroy(&attr);
    return 2;
  }
  _Atomic int gate = 0;
  for (; started < count; started++) {
    jobs[started] = (Job){invoke, context, started, count, &gate, 0};
    if (pthread_create(&threads[started], &attr, run_job, &jobs[started]))
      break;
  }
  pthread_attr_destroy(&attr);
  atomic_store(&gate, started == count ? 1 : -1);
  intptr_t status = started == count ? 0 : 2;
  for (size_t i = 0; i < started; i++) {
    if (pthread_join(threads[i], NULL))
      abort();
    if (!status)
      status = jobs[i].status;
  }
  return status;
}
#endif
