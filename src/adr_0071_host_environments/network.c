#ifdef ALU_NETWORK
#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <sys/socket.h>

#ifdef ALU_LISTEN
#include <sys/mman.h>
#include <ucontext.h>
#ifdef __APPLE__
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
#endif
#if __has_feature(address_sanitizer)
#include <sanitizer/common_interface_defs.h>
#endif
typedef struct {
  ucontext_t machine;
  uint8_t *frame;
  void *fake;
  const void *base;
  size_t size;
} Context;
#endif

// Accepted connections occupy the first slots. Nested outbound calls use
// disjoint slots above those, up to the maximum depth of the call graph.
#ifdef ALU_LISTEN
enum { MAX_STREAMS = 32 };
#else
enum { MAX_STREAMS = 0 };
#endif
typedef struct {
  TcpStream token;
  int fd;
  size_t received, buffered;
  _Bool invalid;
  uint8_t bytes[16384];
  int64_t deadline;
#ifdef ALU_LISTEN
  Context task;
  uint8_t *mapping;
  size_t length;
  short wait;
  int64_t until;
  unsigned budget;
  _Bool done;
#endif
} Stream;
enum { STREAM_COUNT = MAX_STREAMS + ALU_OUTBOUND_STREAMS };
static _Thread_local Stream slots[STREAM_COUNT ? STREAM_COUNT : 1];
static int listener = -1;
static struct sockaddr_in remote;
static Stream *resolve_stream(const TcpStream *token) {
  size_t i = token->f0;
  if (i >= STREAM_COUNT || token != &slots[i].token)
    abort();
  return &slots[i];
}
static int64_t milliseconds_after(int64_t delay) {
  struct timespec now;
  if (clock_gettime(CLOCK_MONOTONIC, &now))
    return -1;
  if (now.tv_sec < 0 || now.tv_nsec < 0 || now.tv_nsec >= 1000000000 ||
      now.tv_sec > (INT64_MAX - delay - now.tv_nsec / 1000000) / 1000) {
    errno = EOVERFLOW;
    return -1;
  }
  return (int64_t)now.tv_sec * 1000 + now.tv_nsec / 1000000 + delay;
}
static int can_retry(int64_t until) {
  if (atomic_load(&stopping)) {
    errno = ECANCELED;
    return 0;
  }
  if (!until)
    return 1;
  int64_t now = milliseconds_after(0);
  if (now < 0)
    return 0;
  if (now < until)
    return 1;
  errno = ETIMEDOUT;
  return 0;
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
#ifdef ALU_LISTEN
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
#endif
static int wait_ready(int fd, short events, int64_t until) {
  struct pollfd p = {fd, events, 0};
  for (;;) {
    if (!can_retry(until))
      return 0;
    int rc = poll(&p, 1, 100);
    if (rc > 0)
      return can_retry(until);
    if (rc < 0 && errno != EINTR)
      return 0;
  }
}

// Do not change file status flags shared with the launching process.
static int stdio_ready(int fd, _Bool writing) {
  int flags = fcntl(fd, F_GETFL);
  if (flags < 0)
    return 0;
  if (!(flags & O_NONBLOCK) && !wait_ready(fd, writing ? POLLOUT : POLLIN, 0))
    return 0;
  if (atomic_load(&stopping)) {
    errno = ECANCELED;
    return 0;
  }
  return 1;
}

static int adopt(int fd, Stream *slot) {
  int one = 1;
  if (setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one))
    return 0;
  int64_t deadline = milliseconds_after(10000);
  if (deadline < 0)
    return 0;
  slot->token.f0 = slot - slots;
  slot->fd = fd;
  slot->invalid = 0;
  slot->buffered = slot->received = 0;
  slot->deadline = deadline;
  return 1;
}
static int close_stream(Stream *slot) {
  int fd = slot->fd;
  slot->fd = -1;
  return close(fd);
}
#ifdef ALU_CONNECT
static Result connect_error(int error) {
  switch (error) {
  case ECONNREFUSED: return ConnectError_Refused;
  case ETIMEDOUT: return ConnectError_TimedOut;
  case ECANCELED: return ConnectError_Cancelled;
  default: return ConnectError_Io(error);
  }
}

static Result socket_close_error(int error) {
  return error == EINTR ? SocketCloseError_Interrupted : SocketCloseError_Io(error);
}

static int connect_remote(int fd) {
  if (!nonblocking(fd))
    return errno;
  if (!connect(fd, (struct sockaddr *)&remote, sizeof remote))
    return 0;
  if (errno != EINPROGRESS)
    return errno;
  int64_t until = milliseconds_after(5000);
  if (until < 0 || !wait_ready(fd, POLLOUT, until))
    return errno;
  int error = 0;
  socklen_t len = sizeof error;
  if (getsockopt(fd, SOL_SOCKET, SO_ERROR, &error, &len))
    return errno;
  return error;
}

static ResultPair with_connection(void *ctx,
                                  intptr_t (*visit)(void *, const TcpStream *)) {
  ResultPair outcome = {0};
  int fd = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
  if (fd < 0) {
    outcome.p0 = connect_error(errno);
    return outcome;
  }
#if ALU_OUTBOUND_STREAMS > 1
  static _Thread_local size_t depth;
  Stream *slot = &slots[MAX_STREAMS + depth];
#else
  Stream *slot = &slots[MAX_STREAMS];
#endif
  int error = connect_remote(fd);
  if (error || !adopt(fd, slot)) {
    outcome.p0 = connect_error(error ? error : errno);
    if (close(fd))
      outcome.p1 = socket_close_error(errno);
    return outcome;
  }
#if ALU_OUTBOUND_STREAMS > 1
  depth++;
#endif
  outcome.p0.value = (uint64_t)visit(ctx, &slot->token);
#if ALU_OUTBOUND_STREAMS > 1
  depth--;
#endif
  if (close_stream(slot))
    outcome.p1 = socket_close_error(errno);
  return outcome;
}
#endif
#ifdef ALU_LISTEN
// No task migrates. Its callback context and the dispatcher remain live
// on the worker stack until all connections finish.
typedef uint8_t (*Visit)(void *, const TcpStream *);
typedef struct {
  Context dispatcher;
  Visit visit;
  void *context;
} Reactor;
static _Thread_local Reactor reactor;
static void arrived(Context *here, Context *previous) {
#if __has_feature(address_sanitizer)
  __sanitizer_finish_switch_fiber(here->fake, &previous->base, &previous->size);
#endif
}
static void switch_task(Context *from, Context *to, _Bool finished) {
  from->frame = next_frame;
  next_frame = to->frame;
#if __has_feature(address_sanitizer)
  __sanitizer_start_switch_fiber(finished ? NULL : &from->fake, to->base,
                                 to->size);
#endif
  if (swapcontext(&from->machine, &to->machine))
    abort();
  arrived(from, to);
}
static void start_connection(int index) {
  Stream *s = &slots[index];
  arrived(&s->task, &reactor.dispatcher);
  reactor.visit(reactor.context, &s->token);
  s->done = 1;
  switch_task(&s->task, &reactor.dispatcher, 1);
  abort();
}
static int prepare_task(Stream *s, size_t page) {
  // A guard below the stack separates it from the task's array region.
  size_t stack = 1024 * 1024;
  size_t frames = (ALU_FRAME_BYTES + page - 1) / page * page;
  s->length = frames + page + stack;
  s->mapping = mmap(NULL, s->length, PROT_READ | PROT_WRITE,
                    MAP_PRIVATE | MAP_ANON, -1, 0);
  if (s->mapping == MAP_FAILED)
    return 0;
  Context *c = &s->task;
  if (mprotect(s->mapping + frames, page, PROT_NONE) ||
      getcontext(&c->machine)) {
    munmap(s->mapping, s->length);
    return 0;
  }
  c->machine.uc_link = NULL;
  c->machine.uc_stack.ss_sp = s->mapping + frames + page;
  c->machine.uc_stack.ss_size = stack;
  c->machine.uc_stack.ss_flags = 0;
  c->base = c->machine.uc_stack.ss_sp;
  c->size = stack;
  c->fake = NULL;
  c->frame = s->mapping;
  s->done = 0;
  s->wait = 0;
  makecontext(&c->machine, (void (*)(void))start_connection, 1,
              (int)(s - slots));
  return 1;
}
static void park(Stream *s, short events, int64_t until) {
  s->wait = events;
  s->until = until;
  switch_task(&s->task, &reactor.dispatcher, 0);
}
static intptr_t serve_connections(void *ctx, Visit visit) {
  long page = sysconf(_SC_PAGESIZE);
  if (page <= 0)
    return 2;
  reactor.visit = visit;
  reactor.context = ctx;
  for (unsigned i = 0; i < MAX_STREAMS; i++)
    slots[i].fd = -1;
  intptr_t status = 0;
  size_t count = 0;
  unsigned turn = 0;
  while (!atomic_load(&stopping) || count) {
    struct pollfd fds[MAX_STREAMS + 1];
    Stream *free_slot = NULL;
    int timeout = 100;
    for (unsigned i = 0; i < MAX_STREAMS; i++) {
      Stream *s = &slots[i];
      if (s->fd < 0)
        free_slot = s;
      else if (!s->wait)
        timeout = 0;
      fds[i] = (struct pollfd){s->fd, s->wait, 0};
    }
    fds[MAX_STREAMS] = (struct pollfd){free_slot ? listener : -1, POLLIN, 0};
    // EINTR gives no readiness information. Still run tasks that yielded
    // their budget and check expired deadlines before polling again.
    int ready = atomic_load(&stopping) ? 0 : poll(fds, MAX_STREAMS + 1, timeout);
    if (ready < 0 && errno != EINTR) {
      status = 2;
      atomic_store(&stopping, 1);
    }
    if (ready > 0 && !atomic_load(&stopping) && free_slot && fds[MAX_STREAMS].revents) {
      int fd = accept(listener, NULL, NULL);
      if (fd < 0) {
        if (errno != EAGAIN && errno != EINTR && errno != ECONNABORTED)
          status = 2;
      } else if (!nonblocking(fd) || !adopt(fd, free_slot)) {
        if (close(fd))
          status = 2;
      } else if (prepare_task(free_slot, (size_t)page)) {
        count++;
      } else {
        close_stream(free_slot);
        status = 2;
      }
    }
    int64_t now = milliseconds_after(0);
    if (now < 0 || status) {
      status = 2;
      atomic_store(&stopping, 1);
    }
    for (unsigned step = 0; step < MAX_STREAMS; step++) {
      unsigned i = (turn + step) % MAX_STREAMS;
      Stream *s = &slots[i];
      if (s->fd < 0)
        continue;
      if (s->wait && !(ready > 0 && fds[i].revents) && (!s->until || now < s->until) &&
          !atomic_load(&stopping))
        continue;
      s->budget = 64;
      switch_task(&reactor.dispatcher, &s->task, 0);
      if (s->done) {
        if (close_stream(s))
          status = 2;
        if (munmap(s->mapping, s->length))
          status = 2;
        s->mapping = NULL;
        count--;
      }
    }
    turn = (turn + 1) % MAX_STREAMS;
    if (status)
      atomic_store(&stopping, 1);
  }
  reactor.visit = NULL;
  reactor.context = NULL;
  return status;
}
#endif

static int stream_ready(Stream *s, short events, int64_t until) {
#ifdef ALU_LISTEN
  if (s->mapping) {
    if (!atomic_load(&stopping))
      park(s, events, until);
    return can_retry(until);
  }
#endif
  return wait_ready(s->fd, events, until);
}
static void fair_turn(Stream *s) {
#ifdef ALU_LISTEN
  if (s->mapping && !atomic_load(&stopping) && !--s->budget)
    park(s, 0, 0);
#endif
}
static Result NetReceive_wait(void *ctx, const TcpStream *stream) {
  Stream *s = resolve_stream(stream);
  if (s->invalid)
    return (Result){.error = READ_ERROR, .value = IO_BINDING};
  if (atomic_load(&stopping))
    return (Result){.error = READ_ERROR, .value = ECANCELED};
  if (s->received == s->buffered) {
    if (!stream_ready(s, POLLIN, 0))
      return (Result){.error = READ_ERROR, .value = errno};
    int64_t deadline = milliseconds_after(30000);
    if (deadline < 0)
      return (Result){.error = READ_ERROR, .value = errno};
    s->deadline = deadline;
  }
  return (Result){0};
}
static Result NetReceive_read(void *ctx, const TcpStream *stream, Array dest) {
  if (!dest.len)
    return (Result){0};
  Stream *s = resolve_stream(stream);
  if (s->invalid)
    return (Result){.error = READ_ERROR, .value = IO_BINDING};
  if (s->fd < 0)
    return (Result){.error = READ_ERROR, .value = EBADF};
  if (s->received == s->buffered) {
    for (;;) {
      fair_turn(s);
      if (atomic_load(&stopping))
        return (Result){.error = READ_ERROR, .value = ECANCELED};
      // Establish the next deadline before recv can consume any input.
      int64_t deadline = milliseconds_after(30000);
      if (deadline < 0)
        return (Result){.error = READ_ERROR, .value = errno};
      ssize_t n = recv(s->fd, s->bytes, sizeof s->bytes, 0);
      if (n >= 0) {
        if ((size_t)n > sizeof s->bytes) {
          s->invalid = 1;
          return (Result){.error = READ_ERROR, .value = IO_BINDING};
        }
        s->received = 0;
        s->buffered = (size_t)n;
        s->deadline = deadline;
        break;
      }
      if (errno == EINTR ? can_retry(s->deadline)
                         : errno == EAGAIN && stream_ready(s, POLLIN, s->deadline))
        continue;
      return (Result){.error = READ_ERROR, .value = errno};
    }
  }
  size_t n = s->buffered - s->received;
  if (n > dest.len)
    n = dest.len;
  if (n)
    memcpy(dest.data, s->bytes + s->received, n);
  s->received += n;
  return (Result){.value = n};
}
static Result NetSend_write(void *ctx, const TcpStream *stream, Bytes bytes) {
  if (!bytes.len)
    return (Result){0};
  Stream *s = resolve_stream(stream);
  if (s->invalid)
    return (Result){.error = WRITE_ERROR, .value = IO_BINDING};
  if (s->fd < 0)
    return (Result){.error = WRITE_ERROR, .value = EBADF};
  size_t request = io_request_size(bytes.len);
  int64_t until = milliseconds_after(3000);
  if (until < 0)
    return (Result){.error = WRITE_ERROR, .value = errno};
  for (;;) {
    fair_turn(s);
    ssize_t n = send(s->fd, bytes.data, request, 0);
    if (n >= 0) {
      if ((size_t)n > request) {
        s->invalid = 1;
        return (Result){.error = WRITE_ERROR, .value = IO_BINDING};
      }
      return (Result){.value = (size_t)n};
    }
    if (errno == EINTR ? can_retry(until)
                       : errno == EAGAIN && stream_ready(s, POLLOUT, until))
      continue;
    return (Result){.error = WRITE_ERROR, .value = errno};
  }
}

#endif
