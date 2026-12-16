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
// Back just this word with data and leave the large worker arrays in BSS.
static _Atomic int stopping __attribute__((section(".data")));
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
static Result Stdout_line(void *ctx, Bytes src) {
  return write_line(&output_fd, src);
}
static Result Stdout_write(void *ctx, Bytes src) {
  if (!src.len)
    return (Result){0};
  ssize_t n;
  do
    n = write(STDOUT_FILENO, src.data, src.len);
  while (n < 0 && errno == EINTR);
  return n > 0 ? (Result){.value = (size_t)n}
               : (Result){.error = WRITE_ERROR, .value = n < 0 ? errno : EIO};
}
static _Bool Entropy_fill(void *ctx, Array dest) {
  return dest.len <= 256 && (!dest.len || getentropy(dest.data, dest.len) == 0);
}
static Result clock_ns(clockid_t clock) {
  struct timespec t;
  if (clock_gettime(clock, &t))
    return (Result){.error = READ_ERROR, .value = errno};
  if (t.tv_nsec < 0 || t.tv_nsec >= 1000000000 || t.tv_sec < 0 ||
      (uint64_t)t.tv_sec > (UINT64_MAX - (uint64_t)t.tv_nsec) / 1000000000)
    return (Result){.error = READ_ERROR, .value = ERANGE};
  return (Result){.value =
                      (uint64_t)t.tv_sec * 1000000000 + (uint64_t)t.tv_nsec};
}
static Result MonoNow_now(void *ctx) { return clock_ns(CLOCK_MONOTONIC); }
static Result WallNow_now(void *ctx) { return clock_ns(CLOCK_REALTIME); }

#ifdef ALU_NETWORK
#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <sys/socket.h>

// The launcher owns the listener. It never mutates its address or
// descriptor while a worker can observe them. Each worker owns one stream.
static int listener = -1;
static struct sockaddr_in remote;
enum { MAX_STREAMS = 32 };
typedef struct {
  int fd;
  size_t received, buffered;
  uint8_t bytes[16384];
  int64_t deadline;
} Stream;
static _Thread_local Stream slots[MAX_STREAMS];
static _Thread_local Stream *active;
static _Thread_local unsigned turn;
static _Thread_local _Bool occupied[MAX_STREAMS];
static int64_t milliseconds(void);
static Stream *vacant(void) {
  for (size_t i = 0; i < MAX_STREAMS; i++)
    if (!occupied[i])
      return &slots[i];
  return NULL;
}
static int64_t milliseconds(void) {
  struct timespec now;
  if (clock_gettime(CLOCK_MONOTONIC, &now))
    return -1;
  return (int64_t)now.tv_sec * 1000 + now.tv_nsec / 1000000;
}
static int endpoint(const char *text, struct sockaddr_in *address) {
  if (!text)
    return 0;
  const char *colon = strchr(text, ':');
  if (!colon || colon == text || colon - text >= INET_ADDRSTRLEN || !colon[1])
    return 0;
  char host[INET_ADDRSTRLEN] = {0};
  memcpy(host, text, colon - text);
  unsigned port = 0;
  for (const char *p = colon + 1; *p; p++) {
    if (*p < '0' || *p > '9')
      return 0;
    port = port * 10 + (*p - '0');
    if (port > 65535)
      return 0;
  }
  *address =
      (struct sockaddr_in){.sin_family = AF_INET, .sin_port = htons(port)};
  return port && inet_pton(AF_INET, host, &address->sin_addr) == 1;
}
static int nonblocking(int fd) {
  int flags = fcntl(fd, F_GETFL);
  return flags >= 0 && fcntl(fd, F_SETFL, flags | O_NONBLOCK) == 0 &&
         fcntl(fd, F_SETFD, FD_CLOEXEC) == 0;
}
static int listen_at(const char *text) {
  struct sockaddr_in addr;
  if (!endpoint(text, &addr))
    return 0;
  int fd = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP), one = 1;
  if (fd < 0)
    return 0;
  if (!nonblocking(fd) ||
      setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one) ||
      bind(fd, (struct sockaddr *)&addr, sizeof addr) ||
      listen(fd, SOMAXCONN)) {
    close(fd);
    return 0;
  }
  listener = fd;
  return 1;
}
static int wait_ready(int fd, short events, int64_t until) {
  struct pollfd p = {fd, events, 0};
  for (;;) {
    if (atomic_load(&stopping)) {
      errno = ECANCELED;
      return 0;
    }
    int64_t now = milliseconds();
    if (now < 0 || (until && now >= until)) {
      errno = ETIMEDOUT;
      return 0;
    }
    int rc = poll(&p, 1, 100);
    if (rc > 0)
      return 1;
    if (rc < 0 && errno != EINTR)
      return 0;
  }
}
static int adopt(int fd, Stream *slot) {
  int one = 1;
  if (setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one)) {
    close(fd);
    return 0;
  }
  active = slot;
  occupied[slot - slots] = 1;
  active->fd = fd;
  active->buffered = active->received = 0;
  active->deadline = milliseconds() + 10000;
  return 1;
}
static _Bool NetConnect_open(void *ctx) {
  if (active || !vacant())
    return 0;
  int fd = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
  if (fd < 0)
    return 0;
  int error = 0;
  socklen_t len = sizeof error;
  if (!nonblocking(fd) ||
      (connect(fd, (struct sockaddr *)&remote, sizeof remote) &&
       (errno != EINPROGRESS ||
        !wait_ready(fd, POLLOUT, milliseconds() + 5000) ||
        getsockopt(fd, SOL_SOCKET, SO_ERROR, &error, &len) || error))) {
    close(fd);
    return 0;
  }
  return adopt(fd, vacant());
}
// A worker can park a stream between requests. Read-ahead bytes stay
// with its descriptor. No worker can take a stream from another worker.
static _Bool NetAccept_park(void *ctx) {
  if (!active)
    return 0;
  active = NULL;
  return 1;
}
static Result NetAccept_next(void *ctx) {
  if (active || listener < 0)
    return (Result){.error = READ_ERROR, .value = EBADF};
  for (;;) {
    struct pollfd fds[MAX_STREAMS + 1];
    Stream *slot = vacant();
    fds[MAX_STREAMS] = (struct pollfd){slot ? listener : -1, POLLIN, 0};
    int timeout = 100;
    for (unsigned i = 0; i < MAX_STREAMS; i++) {
      fds[i] = (struct pollfd){occupied[i] ? slots[i].fd : -1, POLLIN, 0};
      if (occupied[i] && slots[i].buffered > slots[i].received)
        timeout = 0;
    }
    if (!atomic_load(&stopping) && poll(fds, MAX_STREAMS + 1, timeout) < 0) {
      if (errno == EINTR)
        continue;
      return (Result){.error = READ_ERROR, .value = errno};
    }
    for (unsigned step = 0; step <= MAX_STREAMS; step++) {
      unsigned i = (turn + step) % (MAX_STREAMS + 1);
      if (i == MAX_STREAMS) {
        if (!slot || !fds[i].revents || atomic_load(&stopping))
          continue;
        int fd = accept(listener, NULL, NULL);
        if (fd < 0) {
          if (errno == EAGAIN || errno == EINTR || errno == ECONNABORTED)
            continue;
          return (Result){.error = READ_ERROR, .value = errno};
        }
        if (!nonblocking(fd)) {
          close(fd);
          continue;
        }
        if (!adopt(fd, slot))
          continue;
        turn = 0;
        return (Result){.value = 1};
      }
      if (!occupied[i])
        continue;
      if (atomic_load(&stopping) || fds[i].revents ||
          slots[i].received < slots[i].buffered) {
        active = &slots[i];
        active->deadline = milliseconds() + 10000;
        turn = i + 1;
        return (Result){.value = atomic_load(&stopping) ? 3 : 2};
      }
    }
    if (atomic_load(&stopping))
      return (Result){0};
  }
}
static _Bool NetClose_close(void *ctx) {
  if (!active)
    return 0;
  int fd = active->fd;
  occupied[active - slots] = 0;
  active = NULL;
  return close(fd) == 0;
}
static void release_stream(void) {
  for (unsigned i = 0; i < MAX_STREAMS; i++)
    if (occupied[i]) {
      active = &slots[i];
      NetClose_close(NULL);
    }
}
static Result NetReceive_read(void *ctx, Array dest) {
  if (!dest.len)
    return (Result){0};
  if (!active)
    return (Result){.error = READ_ERROR, .value = EBADF};
  if (active->received == active->buffered) {
    for (;;) {
      if (atomic_load(&stopping))
        return (Result){.error = READ_ERROR, .value = ECANCELED};
      ssize_t n = recv(active->fd, active->bytes, sizeof active->bytes, 0);
      if (n >= 0) {
        active->received = 0;
        active->buffered = (size_t)n;
        active->deadline = milliseconds() + 30000;
        break;
      }
      if (errno == EINTR)
        continue;
      if (errno == EAGAIN && wait_ready(active->fd, POLLIN, active->deadline))
        continue;
      return (Result){.error = READ_ERROR, .value = errno};
    }
  }
  size_t n = active->buffered - active->received;
  if (n > dest.len)
    n = dest.len;
  if (n)
    memcpy(dest.data, active->bytes + active->received, n);
  active->received += n;
  return (Result){.value = n};
}
static Result NetSend_write(void *ctx, Bytes bytes) {
  if (!bytes.len)
    return (Result){0};
  if (!active)
    return (Result){.error = WRITE_ERROR, .value = EBADF};
  int64_t until = milliseconds() + 3000;
  for (;;) {
    ssize_t n = send(active->fd, bytes.data, bytes.len, 0);
    if (n > 0)
      return (Result){.value = (size_t)n};
    if (n < 0 && errno == EINTR)
      continue;
    if (n < 0 && errno == EAGAIN && wait_ready(active->fd, POLLOUT, until))
      continue;
    return (Result){.error = WRITE_ERROR, .value = n == 0 ? EIO : errno};
  }
}
#else
static void release_stream(void) {}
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
  release_stream();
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
static int prepare_host(void) {
#ifdef ALU_PARALLEL
  const char *workers = getenv("ALUNAN_THREADS");
  if (!workers || strcmp(workers, "all"))
    return 0;
#endif
#ifdef ALU_CONNECT
  if (!endpoint(getenv("ALUNAN_CONNECT"), &remote))
    return 0;
#endif
#ifdef ALU_LISTEN
  if (!listen_at(getenv("ALUNAN_LISTEN")))
    return 0;
#endif
#if defined(ALU_NETWORK) || defined(ALU_OUTPUT)
  signal(SIGPIPE, SIG_IGN);
#endif
#ifdef ALU_NETWORK
  signal(SIGINT, request_stop);
  signal(SIGTERM, request_stop);
#endif
  return 1;
}
static int finish_host(int status) {
  release_stream();
#ifdef ALU_LISTEN
  if (close(listener))
    return 2;
#endif
  return status;
}
