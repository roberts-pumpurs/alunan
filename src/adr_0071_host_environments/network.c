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

typedef struct {
  TcpStream token;
  int fd;
  size_t received, buffered;
  _Bool invalid;
  uint8_t bytes[16384];
  int64_t deadline;
} Stream;

#define ALU_NESTED_STREAMS (ALU_OUTBOUND_STREAMS > 1 || ALU_TASK_STREAMS > 1)

#ifdef ALU_LISTEN
enum { MAX_STREAMS = 32 };
typedef struct {
  Stream incoming;
  Context task;
  uint8_t *mapping;
  size_t length;
  int wait_fd;
  short wait;
  int64_t until;
  size_t budget;
  _Bool done;
#if ALU_NESTED_STREAMS
  size_t depth;
#endif
} Task;
static _Thread_local Task tasks[MAX_STREAMS];
static _Thread_local Task *current_task;
static void park(int fd, short events, int64_t until);
#endif
static int listener = -1;
typedef union {
  struct sockaddr addr;
  struct sockaddr_in v4;
  struct sockaddr_in6 v6;
} TcpEndpoint;
static TcpEndpoint remote;
static const TcpEndpoint *const numeric_peer = &remote;

static socklen_t endpoint_size(const TcpEndpoint *ep) {
  return ep->addr.sa_family == AF_INET6 ? sizeof ep->v6 : sizeof ep->v4;
}

// The accepted stream has index zero. Each outbound scope borrows the
// next slot from its own task mapping or from the calling thread.
#if ALU_OUTBOUND_STREAMS
#ifdef ALU_EXTERNAL_OUTGOING
extern _Thread_local Stream outgoing[];
#else
static _Thread_local Stream outgoing[ALU_OUTBOUND_STREAMS];
#endif
#endif
static Stream *stream_at(size_t index) {
#ifdef ALU_LISTEN
  if (current_task) {
    if (!index)
      return &current_task->incoming;
#if ALU_TASK_STREAMS
    if (index <= ALU_TASK_STREAMS)
      return &((Stream *)current_task->mapping)[index - 1];
#endif
    abort();
  }
#endif
#if ALU_OUTBOUND_STREAMS
  if (index && index <= ALU_OUTBOUND_STREAMS)
    return &outgoing[index - 1];
#endif
  abort();
}
static Stream *resolve_stream(const TcpStream *token) {
  Stream *slot = stream_at(token->f0);
  if (token != &slot->token)
    abort();
  return slot;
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
// A zero timestamp means no deadline. The upper bound lets a thread
// observe a stop request even when another thread received the signal.
enum { POLL_INTERVAL_MS = 100 };
static int poll_delay(int64_t until) {
  if (!until)
    return POLL_INTERVAL_MS;
  int64_t now = milliseconds_after(0);
  if (now < 0)
    return -1;
  if (now >= until) {
    errno = ETIMEDOUT;
    return 0;
  }
  return until - now < POLL_INTERVAL_MS ? (int)(until - now) : POLL_INTERVAL_MS;
}
static int can_retry(int64_t until) {
  if (atomic_load(&stopping)) {
    errno = ECANCELED;
    return 0;
  }
  return poll_delay(until) > 0;
}
static uint16_t parse_port(const char *text) {
  unsigned port = 0;
  for (const char *p = text; *p; p++) {
    if (*p < '0' || *p > '9')
      return 0;
    port = port * 10 + (*p - '0');
    if (port > 65535)
      return 0;
  }
  return htons(port);
}
static int endpoint(const char *text, TcpEndpoint *address, _Bool listening) {
  if (!text)
    return 0;
  _Bool v6 = *text == '[';
  const char *start = v6 ? text + 1 : text;
  const char *end = strchr(start, v6 ? ']' : ':');
  if (!end || end == start || end - start >= INET6_ADDRSTRLEN)
    return 0;
  const char *colon = v6 ? end + 1 : end;
  if (*colon != ':')
    return 0;
  char host[INET6_ADDRSTRLEN] = {0};
  memcpy(host, start, end - start);
  // Darwin can discard a zone suffix and accepts zero-padded IPv4 octets.
  // Require the same numeric spelling on both hosts, including dotted tails.
  if (strchr(host, '%'))
    return 0;
  if (strchr(host, '.')) {
    const char *octet = host;
    for (const char *p = host; *p; p++)
      if (*p == ':')
        octet = p + 1;
    while (octet) {
      if (octet[0] == '0' && octet[1] && octet[1] != '.')
        return 0;
      const char *dot = strchr(octet, '.');
      octet = dot ? dot + 1 : NULL;
    }
  }
  uint16_t port = parse_port(colon + 1);
  if (!port)
    return 0;
  if (v6) {
    address->v6 = (struct sockaddr_in6){.sin6_family = AF_INET6,
                                        .sin6_port = port};
    struct in6_addr *ip = &address->v6.sin6_addr;
    return inet_pton(AF_INET6, host, ip) == 1 && !IN6_IS_ADDR_V4MAPPED(ip) &&
           (listening || !IN6_IS_ADDR_UNSPECIFIED(ip));
  }
  address->v4 = (struct sockaddr_in){.sin_family = AF_INET, .sin_port = port};
  return inet_pton(AF_INET, host, &address->v4.sin_addr) == 1 &&
         (listening || address->v4.sin_addr.s_addr != INADDR_ANY);
}
#ifdef ALU_RESOLVE
#include <netdb.h>
enum { MAX_DESTINATIONS = 8 };
static TcpEndpoint destinations[MAX_DESTINATIONS];
static size_t destination_count;
static char hostname[254];
static size_t hostname_len;
static uint16_t service_port;

static int resolver_grants(const char *name, const char *allowed) {
  if (!name || !allowed)
    return 0;
  // ASCII labels. A final label starting with a letter excludes numeric
  // literals, including the short, octal and hex forms some hosts accept.
  size_t i = 0, label = 0;
  for (; name[i] && name[i] != ':'; i++) {
    if (i >= sizeof hostname - 1)
      return 0;
    char c = name[i];
    if (c == '.') {
      if (i == label || name[i - 1] == '-')
        return 0;
      label = i + 1;
    } else if (i - label >= 63 ||
               !((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') ||
                 (c >= '0' && c <= '9') || (i != label && c == '-')))
      return 0;
    hostname[i] = c;
  }
  if (i == label || name[i - 1] == '-' ||
      (name[label] >= '0' && name[label] <= '9') || name[i] != ':')
    return 0;
  hostname_len = i;
  service_port = parse_port(name + i + 1);
  if (!service_port)
    return 0;
  for (;;) {
    if (destination_count == MAX_DESTINATIONS)
      return 0;
    const char *end = strchr(allowed, ',');
    char item[INET6_ADDRSTRLEN + 8] = {0};
    if (end) {
      if ((size_t)(end - allowed) >= sizeof item)
        return 0;
      memcpy(item, allowed, end - allowed);
    }
    if (!endpoint(end ? item : allowed, &destinations[destination_count++], 0))
      return 0;
    if (!end)
      break;
    allowed = end + 1;
  }
  remote = destinations[0];
  return 1;
}

static _Bool Resolve_matches(void *ctx, Bytes authority) {
  size_t end = authority.len;
  for (unsigned port = ntohs(service_port); port; port /= 10) {
    if (!end || authority.data[--end] != '0' + port % 10)
      return 0;
  }
  return end == hostname_len + 1 && authority.data[hostname_len] == ':' &&
         !memcmp(authority.data, hostname, hostname_len);
}

static int matches_grant(const struct addrinfo *answer, const TcpEndpoint *grant) {
  if (!answer->ai_addr || answer->ai_family != grant->addr.sa_family ||
      answer->ai_addrlen != endpoint_size(grant) ||
      answer->ai_addr->sa_family != answer->ai_family)
    return 0;
  if (answer->ai_family == AF_INET) {
    const struct sockaddr_in *v4 = (const struct sockaddr_in *)answer->ai_addr;
    return service_port == grant->v4.sin_port &&
           v4->sin_addr.s_addr == grant->v4.sin_addr.s_addr;
  }
  const struct sockaddr_in6 *v6 = (const struct sockaddr_in6 *)answer->ai_addr;
  return !v6->sin6_scope_id && service_port == grant->v6.sin6_port &&
         !memcmp(&v6->sin6_addr, &grant->v6.sin6_addr, sizeof v6->sin6_addr);
}
#endif
static int nonblocking(int fd) {
  int flags = fcntl(fd, F_GETFL);
  return flags >= 0 && fcntl(fd, F_SETFL, flags | O_NONBLOCK) == 0 &&
         fcntl(fd, F_SETFD, FD_CLOEXEC) == 0;
}
#ifdef ALU_LISTEN
static _Atomic long admission_slots;

// Other workers can admit or retire a task during poll. On contention
// try the updated count before returning to the dispatcher.
static int reserve_admission(void) {
  long available = atomic_load(&admission_slots);
  while (available > 0) {
    if (atomic_compare_exchange_weak(&admission_slots, &available, available - 1))
      return 1;
  }
  return 0;
}

// Before workers start, count usable descriptors up to the largest
// possible demand. An inherited descriptor can leave holes, and the
// kernel may reject new descriptors below the reported open-file limit.
static long admission_capacity(int fd) {
  size_t workers = 1;
#ifdef ALU_PARALLEL
  workers = Threads_count(NULL);
#elif defined(ALU_SPLIT_WORKERS)
  workers = 2;
#endif
  size_t per_task = 1 + ALU_TASK_STREAMS;
  size_t outer = workers * ALU_OUTBOUND_STREAMS;
  size_t demand = outer + workers * MAX_STREAMS * per_task;
  size_t found = 0;
  int next = fd + 1;
  while (found < demand) {
    int probe = fcntl(fd, F_DUPFD_CLOEXEC, next);
    if (probe < 0) {
      if (errno == EINVAL || errno == EMFILE || errno == ENFILE)
        break;
      return 0;
    }
    if (close(probe))
      return 0;
    found++;
    next = probe + 1;
  }
  return found > outer ? (long)((found - outer) / per_task) : 0;
}

static int listen_at(const char *text) {
  TcpEndpoint addr;
  if (!endpoint(text, &addr, 1))
    return 0;
  int fd = socket(addr.addr.sa_family, SOCK_STREAM, IPPROTO_TCP), one = 1;
  if (fd < 0)
    return 0;
  long slots;
  if (!nonblocking(fd) ||
      setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one) ||
      (addr.addr.sa_family == AF_INET6 &&
       setsockopt(fd, IPPROTO_IPV6, IPV6_V6ONLY, &one, sizeof one)) ||
      bind(fd, &addr.addr, endpoint_size(&addr)) ||
      !(slots = admission_capacity(fd)) ||
      listen(fd, SOMAXCONN)) {
    close(fd);
    return 0;
  }
  listener = fd;
  atomic_store(&admission_slots, slots);
  return 1;
}
#endif
static int wait_ready(int fd, short events, int64_t until) {
  struct pollfd p = {fd, events, 0};
  for (;;) {
    if (atomic_load(&stopping)) {
      errno = ECANCELED;
      return 0;
    }
    int delay = poll_delay(until);
    if (delay <= 0)
      return 0;
    int rc = poll(&p, 1, delay);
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
#ifdef ALU_LISTEN
  // An external change after launch must not send a task into a blocking wait.
  if (current_task && !(flags & O_NONBLOCK)) {
    errno = EINVAL;
    return 0;
  }
#endif
  if (!(flags & O_NONBLOCK) && !wait_ready(fd, writing ? POLLOUT : POLLIN, 0))
    return 0;
  if (atomic_load(&stopping)) {
    errno = ECANCELED;
    return 0;
  }
  return 1;
}

static int socket_ready(int fd, short events, int64_t until) {
#ifdef ALU_LISTEN
  if (current_task) {
    if (!atomic_load(&stopping))
      park(fd, events, until);
    return can_retry(until);
  }
#endif
  return wait_ready(fd, events, until);
}

static void fair_turn(void) {
#ifdef ALU_LISTEN
  if (current_task && !atomic_load(&stopping) && !--current_task->budget)
    park(-1, 0, 0);
#endif
}

// Keep the descriptor write in the admission graph audited by tests/admission_ir.py.
static inline __attribute__((always_inline)) int adopt(int fd, Stream *slot, size_t index) {
  int one = 1;
  if (setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one))
    return 0;
  int64_t deadline = milliseconds_after(10000);
  if (deadline < 0)
    return 0;
  slot->token.f0 = index;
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

static int connect_remote(int fd, const TcpEndpoint *peer) {
  if (!nonblocking(fd))
    return errno;
  if (!connect(fd, &peer->addr, endpoint_size(peer)))
    return 0;
  if (errno != EINPROGRESS)
    return errno;
  int64_t until = milliseconds_after(5000);
  if (until < 0 || !socket_ready(fd, POLLOUT, until))
    return errno;
  int error = 0;
  socklen_t len = sizeof error;
  if (getsockopt(fd, SOL_SOCKET, SO_ERROR, &error, &len))
    return errno;
  return error;
}

typedef Result (*ExchangeVisitor)(void *, const TcpStream *);

static ResultPair with_connection(void *ctx, ExchangeVisitor visit,
                                const TcpEndpoint *const *peers, size_t count) {
  ResultPair outcome = {0};
  fair_turn();
  int error = 0;
  int fd = -1;
  for (size_t i = 0; i < count; i++) {
    if (atomic_load(&stopping)) {
      outcome.p0 = ConnectError_Cancelled;
      return outcome;
    }
    fd = socket(peers[i]->addr.sa_family, SOCK_STREAM, IPPROTO_TCP);
    if (fd < 0) {
      error = errno;
      continue;
    }
    error = connect_remote(fd, peers[i]);
    if (atomic_load(&stopping))
      error = ECANCELED;
    if (!error)
      break;
    if (close(fd)) {
      outcome.p0 = connect_error(error);
      outcome.p1 = socket_close_error(errno);
      return outcome;
    }
  }
  if (error) {
    outcome.p0 = connect_error(error);
    return outcome;
  }
#if ALU_NESTED_STREAMS
  static _Thread_local size_t thread_depth;
  size_t *depth = &thread_depth;
#ifdef ALU_LISTEN
  if (current_task)
    depth = &current_task->depth;
#endif
  size_t index = *depth + 1;
#else
  size_t index = 1;
#endif
  Stream *slot = stream_at(index);
  if (!adopt(fd, slot, index)) {
    outcome.p0 = connect_error(errno);
    if (close(fd))
      outcome.p1 = socket_close_error(errno);
    return outcome;
  }
#if ALU_NESTED_STREAMS
  ++*depth;
#endif
  outcome.p0 = visit(ctx, &slot->token);
#if ALU_NESTED_STREAMS
  --*depth;
#endif
  if (close_stream(slot))
    outcome.p1 = socket_close_error(errno);
  return outcome;
}

#ifdef ALU_RESOLVE
static ResultPair with_resolved_connection(void *ctx, ExchangeVisitor visit) {
  if (atomic_load(&stopping))
    return (ResultPair){.p0 = ConnectError_Cancelled};
  struct addrinfo hints = {.ai_family = AF_UNSPEC, .ai_socktype = SOCK_STREAM,
                           .ai_protocol = IPPROTO_TCP};
  struct addrinfo *answers = NULL;
  int status = getaddrinfo(hostname, NULL, &hints, &answers);
  if (status) {
    if (atomic_load(&stopping))
      return (ResultPair){.p0 = ConnectError_Cancelled};
    return (ResultPair){.p0 = status == EAI_NONAME ? ConnectError_NameNotFound
                                                  : ConnectError_ResolutionFailed};
  }
  // Keep only granted endpoints in resolver order. Never hand a resolver
  // pointer to connect or retain the host list across a suspension.
  const TcpEndpoint *peers[MAX_DESTINATIONS];
  size_t count = 0;
  for (const struct addrinfo *a = answers; a && count < destination_count; a = a->ai_next) {
    size_t i = 0;
    while (i < destination_count && !matches_grant(a, &destinations[i]))
      i++;
    if (i == destination_count)
      continue;
    size_t j = 0;
    while (j < count && peers[j] != &destinations[i])
      j++;
    if (j == count)
      peers[count++] = &destinations[i];
  }
  if (answers)
    freeaddrinfo(answers);
  if (atomic_load(&stopping))
    return (ResultPair){.p0 = ConnectError_Cancelled};
  if (!count)
    return (ResultPair){.p0 = ConnectError_AddressDenied};
  return with_connection(ctx, visit, peers, count);
}
#endif
#endif
#ifdef ALU_LISTEN
// No task migrates. Its callback context and the dispatcher remain live
// on the worker stack until all connections finish.
typedef uint8_t (*Visit)(void *, const TcpStream *);
typedef struct {
  Context dispatcher;
  Visit visit;
  void *context;
  size_t page, count;
  uint32_t ready;
  int64_t retry_at;
  intptr_t status;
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
  Task *s = &tasks[index];
  arrived(&s->task, &reactor.dispatcher);
  reactor.visit(reactor.context, &s->incoming.token);
  s->done = 1;
  switch_task(&s->task, &reactor.dispatcher, 1);
  abort();
}
static int prepare_task(Task *s, size_t page) {
  // A guard below the stack separates it from the task's array region.
  size_t stack = 1024 * 1024;
  size_t sockets = ALU_TASK_STREAMS * sizeof(Stream);
  size_t frames = (sockets + ALU_FRAME_BYTES + page - 1) / page * page;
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
  c->frame = s->mapping + sockets;
  s->done = 0;
  s->wait = 0;
  makecontext(&c->machine, (void (*)(void))start_connection, 1,
              (int)(s - tasks));
  return 1;
}
static void park(int fd, short events, int64_t until) {
  Task *s = current_task;
  s->wait_fd = fd;
  s->wait = events;
  s->until = until;
  switch_task(&s->task, &reactor.dispatcher, 0);
}
// A readiness snapshot belongs to the calling thread. Only the scope's
// driver can enter the dispatcher, never a suspended connection or its peers.
static Result poll_connections(size_t limit, uint32_t ms, _Bool signals) {
  if (!reactor.visit || current_task || !limit || limit > MAX_STREAMS ||
      atomic_load(&stopping))
    return (Result){.error = READ_ERROR, .value = ECANCELED};
  intptr_t status = 0;
  int64_t retry_at = reactor.retry_at;
  // Even ignored poll entries count against the descriptor limit.
  struct pollfd fds[MAX_STREAMS + 2];
  nfds_t waiting[MAX_STREAMS], n = 0;
  Task *free_slot = NULL;
  _Bool runnable = 0;
  int64_t nearest = retry_at;
  for (unsigned i = 0; i < MAX_STREAMS; i++) {
    Task *s = &tasks[i];
    if (s->incoming.fd < 0) {
      if (i < limit) free_slot = s;
    } else if (!s->wait)
      runnable = 1;
    else {
      if (s->until && (!nearest || s->until < nearest))
        nearest = s->until;
      waiting[i] = n;
      fds[n++] = (struct pollfd){s->wait_fd, s->wait, 0};
    }
  }
  nfds_t admission = n;
  if (free_slot && !retry_at && atomic_load(&admission_slots))
    fds[n++] = (struct pollfd){listener, POLLIN, 0};
  // EINTR gives no readiness information. Still run tasks that yielded
  // their budget and check expired deadlines before polling again.
  int timeout = runnable ? 0 : poll_delay(nearest);
  if (timeout > 0 && ms < (uint32_t)timeout)
    timeout = (int)ms;
  int ready = 0;
  if (timeout >= 0 && !atomic_load(&stopping)) {
#ifdef ALU_PARALLEL
    if (signals)
      ready = poll_worker(fds, n, timeout);
    else
#endif
      ready = poll(fds, n, timeout);
  }
  if (timeout < 0 || (ready < 0 && errno != EINTR)) {
    status = 2;
    atomic_store(&stopping, 1);
  }
  // Reserve before accept. A failed accept can discard a queued peer.
  if (ready > 0 && !atomic_load(&stopping) && admission < n && fds[admission].revents &&
      reserve_admission()) {
    int fd = accept(listener, NULL, NULL);
    if (fd < 0) {
      if (errno == EMFILE || errno == ENFILE) {
        // A queued connection keeps the listener readable. Poll only
        // existing streams until the next admission attempt.
        retry_at = milliseconds_after(POLL_INTERVAL_MS);
        if (retry_at < 0)
          status = 2;
      } else if (errno != EAGAIN && errno != EINTR && errno != ECONNABORTED)
        status = 2;
    } else if (!nonblocking(fd) || !adopt(fd, &free_slot->incoming, 0)) {
      if (close(fd))
        status = 2;
    } else if (prepare_task(free_slot, reactor.page)) {
      reactor.count++;
    } else {
      close_stream(&free_slot->incoming);
      status = 2;
    }
    if (free_slot->incoming.fd < 0)
      atomic_fetch_add(&admission_slots, 1);
  }
  int64_t now = milliseconds_after(0);
  if (now >= retry_at)
    retry_at = 0;
  if (now < 0 || status) {
    status = 2;
    atomic_store(&stopping, 1);
  }
  reactor.retry_at = retry_at;
  if (status)
    reactor.status = status;
  reactor.ready = 0;
  for (unsigned i = 0; i < MAX_STREAMS; i++) {
    Task *s = &tasks[i];
    if (s->incoming.fd >= 0 && s->wait &&
        ((ready > 0 && fds[waiting[i]].revents) || (s->until && now >= s->until)))
      s->wait = 0;
    if (s->incoming.fd >= 0 && !s->wait)
      reactor.ready |= UINT32_C(1) << i;
  }
  if (atomic_load(&stopping))
    return (Result){.error = READ_ERROR, .value = ECANCELED};
  return (Result){.value = reactor.count};
}

static Result NetAccept_poll(void *ctx, size_t limit) {
  return poll_connections(limit, POLL_INTERVAL_MS, 0);
}

static Result NetAccept_pollFor(void *ctx, size_t limit, uint32_t ms) {
  return poll_connections(limit, ms, 1);
}

// Only this worker can change its slots. No notification outlives a poll round.
static uint32_t NetAccept_ready(void *ctx) {
  return reactor.visit && !current_task ? reactor.ready : 0;
}

static uint8_t NetAccept_resume(void *ctx, size_t index, size_t budget) {
  if (!reactor.visit || current_task || index >= MAX_STREAMS || !budget)
    return 0;
  Task *s = &tasks[index];
  if (s->incoming.fd < 0 || (s->wait && !atomic_load(&stopping)))
    return 0;
  reactor.ready &= ~(UINT32_C(1) << index);
  s->budget = budget;
  current_task = s;
  switch_task(&reactor.dispatcher, &s->task, 0);
  current_task = NULL;
  if (s->done) {
    int failed = close_stream(&s->incoming);
    if (munmap(s->mapping, s->length) || failed) {
      reactor.status = 2;
      atomic_store(&stopping, 1);
    }
    s->mapping = NULL;
    atomic_fetch_add(&admission_slots, 1);
    reactor.count--;
  }
  return 0;
}

typedef intptr_t (*Drive)(void *);
static intptr_t serve_connections(void *driver, Drive drive, void *ctx, Visit visit) {
  long page = sysconf(_SC_PAGESIZE);
  if (page <= 0 || reactor.visit)
    return 2;
  reactor = (Reactor){.visit = visit, .context = ctx, .page = (size_t)page};
  for (unsigned i = 0; i < MAX_STREAMS; i++)
    tasks[i].incoming.fd = -1;
  intptr_t status = drive(driver);
  // Even an early return must unwind every live loan before releasing ctx.
  if (reactor.count) {
    atomic_store(&stopping, 1);
    for (unsigned i = 0; i < MAX_STREAMS; i++)
      NetAccept_resume(NULL, i, 1);
    if (reactor.count)
      abort();
  }
  reactor.visit = NULL;
  reactor.context = NULL;
  return reactor.status ? reactor.status : status;
}
#endif

static Result NetReceive_wait(void *ctx, const TcpStream *stream) {
  Stream *s = resolve_stream(stream);
  if (s->invalid)
    return (Result){.error = READ_ERROR, .value = IO_BINDING};
  if (atomic_load(&stopping))
    return (Result){.error = READ_ERROR, .value = ECANCELED};
  if (s->received == s->buffered) {
    if (!socket_ready(s->fd, POLLIN, 0))
      return (Result){.error = READ_ERROR, .value = errno};
    int64_t deadline = milliseconds_after(30000);
    if (deadline < 0)
      return (Result){.error = READ_ERROR, .value = errno};
    s->deadline = deadline;
  }
  return (Result){0};
}
static Result receive_bytes(const TcpStream *stream, Array dest, const int64_t *limit,
                            const uint8_t *delimiter) {
  if (!dest.len)
    return (Result){0};
  Stream *s = resolve_stream(stream);
  if (s->invalid)
    return (Result){.error = READ_ERROR, .value = IO_BINDING};
  if (s->fd < 0)
    return (Result){.error = READ_ERROR, .value = EBADF};
  if (limit && s->received != s->buffered) {
    if (atomic_load(&stopping))
      return (Result){.error = READ_ERROR, .value = ECANCELED};
    int64_t now = milliseconds_after(0);
    if (now < 0 || now >= *limit)
      return (Result){.error = READ_ERROR, .value = now < 0 ? errno : ETIMEDOUT};
  }
  if (s->received == s->buffered) {
    int64_t until = s->deadline;
    if (limit && *limit < until)
      until = *limit;
    for (;;) {
      fair_turn();
      if (atomic_load(&stopping))
        return (Result){.error = READ_ERROR, .value = ECANCELED};
      // Establish the next deadline before recv can consume any input.
      int64_t now = milliseconds_after(0);
      if (now < 0)
        return (Result){.error = READ_ERROR, .value = errno};
      if (limit && now >= *limit)
        return (Result){.error = READ_ERROR, .value = ETIMEDOUT};
      if (now > INT64_MAX - 30000)
        return (Result){.error = READ_ERROR, .value = EOVERFLOW};
      ssize_t n = recv(s->fd, s->bytes, sizeof s->bytes, 0);
      if (n >= 0) {
        if ((size_t)n > sizeof s->bytes) {
          s->invalid = 1;
          return (Result){.error = READ_ERROR, .value = IO_BINDING};
        }
        s->received = 0;
        s->buffered = (size_t)n;
        s->deadline = now + 30000;
        break;
      }
      if (errno == EINTR ? can_retry(until)
                         : errno == EAGAIN && socket_ready(s->fd, POLLIN, until))
        continue;
      return (Result){.error = READ_ERROR, .value = errno};
    }
  }
  size_t n = s->buffered - s->received;
  if (n > dest.len)
    n = dest.len;
  const uint8_t *start = s->bytes + s->received;
  if (delimiter && n) {
    const uint8_t *at = memchr(start, *delimiter, n);
    if (at)
      n = (size_t)(at - start) + 1;
  }
  if (n)
    memcpy(dest.data, start, n);
  s->received += n;
  return (Result){.value = n};
}
static Result NetReceive_read(void *ctx, const TcpStream *stream, Array dest) {
  return receive_bytes(stream, dest, NULL, NULL);
}
#ifdef ReadDeadlineResult
static ReadDeadlineResult NetReceive_deadline(void *ctx, const TcpStream *stream,
                                             uint32_t milliseconds) {
  if (resolve_stream(stream)->invalid)
    return (ReadDeadlineResult){.error = READ_ERROR, .value = IO_BINDING};
  if (atomic_load(&stopping))
    return (ReadDeadlineResult){.error = READ_ERROR, .value = ECANCELED};
  int64_t until = milliseconds_after(milliseconds);
  if (until < 0)
    return (ReadDeadlineResult){.error = READ_ERROR, .value = errno};
  return (ReadDeadlineResult){.record = {(uint64_t)until}};
}
static Result NetReceive_readBefore(void *ctx, const TcpStream *stream,
                                    const ReadDeadline *deadline, Array dest) {
  int64_t until = (int64_t)deadline->f0;
  return receive_bytes(stream, dest, &until, NULL);
}
static Result NetReceive_readUntilBefore(void *ctx, const TcpStream *stream,
                                         const ReadDeadline *deadline,
                                         uint8_t delimiter, Array dest) {
  int64_t until = (int64_t)deadline->f0;
  return receive_bytes(stream, dest, &until, &delimiter);
}
#endif
static Result send_bytes(const TcpStream *stream, Bytes bytes, const int64_t *limit) {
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
  if (limit && *limit < until)
    until = *limit;
  for (;;) {
    fair_turn();
    // A task can spend its remaining time queued behind another writer.
    if (limit) {
      int64_t now = milliseconds_after(0);
      if (now < 0 || now >= until)
        return (Result){.error = WRITE_ERROR, .value = now < 0 ? errno : ETIMEDOUT};
    }
    ssize_t n = send(s->fd, bytes.data, request, 0);
    if (n >= 0) {
      if ((size_t)n > request) {
        s->invalid = 1;
        return (Result){.error = WRITE_ERROR, .value = IO_BINDING};
      }
      return (Result){.value = (size_t)n};
    }
    if (errno == EINTR ? can_retry(until)
                       : errno == EAGAIN && socket_ready(s->fd, POLLOUT, until))
      continue;
    return (Result){.error = WRITE_ERROR, .value = errno};
  }
}
static Result NetSend_write(void *ctx, const TcpStream *stream, Bytes bytes) {
  return send_bytes(stream, bytes, NULL);
}
#ifdef WriteDeadlineResult
static WriteDeadlineResult NetSend_deadline(void *ctx, const TcpStream *stream,
                                           uint32_t milliseconds) {
  if (resolve_stream(stream)->invalid)
    return (WriteDeadlineResult){.error = WRITE_ERROR, .value = IO_BINDING};
  // A cancelled read can still be followed by a nonblocking close reply.
  int64_t until = milliseconds_after(milliseconds);
  if (until < 0)
    return (WriteDeadlineResult){.error = WRITE_ERROR, .value = errno};
  return (WriteDeadlineResult){.record = {(uint64_t)until}};
}
static Result NetSend_writeBefore(void *ctx, const TcpStream *stream,
                                 const WriteDeadline *deadline, Bytes bytes) {
  int64_t until = (int64_t)deadline->f0;
  return send_bytes(stream, bytes, &until);
}
#endif

#endif
