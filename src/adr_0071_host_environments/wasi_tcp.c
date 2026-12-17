typedef struct { Bytes key, value; } Variable;
typedef struct { Variable *data; size_t len; } EnvironmentList;
typedef struct {
  uint8_t code;
#ifdef P3
  struct { uint8_t present; Bytes detail; } other;
#endif
} SocketError;
typedef struct {
  uint8_t failed;
  union { uint32_t socket; SocketError error; };
} SocketReply;

IMPORT("cli/environment", "get-environment") void get_environment(EnvironmentList *);

static _Bool granted_peer(size_t port) {
  if (!port || port > 65535)
    return 0;
  EnvironmentList env;
  nested_list = 1;
  nested_used = 0;
  get_environment(&env);
  nested_list = 0;
  static const char key[] = "ALUNAN_WASI_CONNECT";
  static const char prefix[] = "127.0.0.1:";
  if (env.len != 1 || env.data->key.len != sizeof key - 1 ||
      memcmp(env.data->key.data, key, sizeof key - 1))
    return 0;
  Bytes peer = env.data->value;
  size_t start = sizeof prefix - 1;
  if (peer.len <= start || peer.len > start + 5 ||
      memcmp(peer.data, prefix, start) || peer.data[start] == '0')
    return 0;
  size_t granted = 0;
  for (size_t i = start; i < peer.len; ++i) {
    if (peer.data[i] < '0' || peer.data[i] > '9')
      return 0;
    granted = granted * 10 + peer.data[i] - '0';
  }
  return port == granted;
}

#ifndef P3
typedef struct { uint8_t failed, error; } StartReply;
typedef struct {
  uint8_t failed;
  union {
    struct { uint32_t input, output; };
    uint8_t error;
  };
} ConnectReply;

IMPORT("sockets/instance-network", "instance-network") uint32_t instance_network(void);
IMPORT("sockets/network", "[resource-drop]network") void drop_network(uint32_t);
IMPORT("sockets/tcp-create-socket", "create-tcp-socket")
void create_tcp_socket(uint32_t, SocketReply *);
IMPORT("sockets/tcp", "[method]tcp-socket.start-connect")
void start_connect(uint32_t, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t,
                   uint32_t, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t,
                   uint32_t, uint32_t, StartReply *);
IMPORT("sockets/tcp", "[method]tcp-socket.finish-connect")
void finish_connect(uint32_t, ConnectReply *);
IMPORT("sockets/tcp", "[method]tcp-socket.subscribe") uint32_t subscribe_tcp(uint32_t);
IMPORT("sockets/tcp", "[resource-drop]tcp-socket") void drop_socket(uint32_t);
IMPORT("io/poll", "[method]pollable.block") void block_tcp(uint32_t);
IMPORT("io/poll", "[resource-drop]pollable") void drop_pollable(uint32_t);

static Result exchange_bytes(uint32_t writer, uint32_t reader, Bytes request, Array reply) {
  while (request.len) {
    size_t n = request.len < LIMIT ? request.len : LIMIT;
    WriteReply r;
    write_chunk(writer, request.data, n, &r);
    if (r.failed == 1 && !r.error.tag) {
      drop_error(r.error.error);
      return WasiTcpError_Write;
    }
    if (r.failed == 1 && r.error.tag == 1)
      return WasiTcpError_WriteClosed;
    if (r.failed)
      return WasiTcpError_BindingError;
    request.data += n;
    request.len -= n;
  }
  size_t used = 0;
  while (used < reply.len) {
    size_t room = reply.len - used;
    size_t ask = room < LIMIT ? room : LIMIT;
    ReadReply r;
    read_chunk(reader, ask, &r);
    if (r.failed == 1 && !r.error.tag) {
      drop_error(r.error.error);
      return WasiTcpError_Read(used);
    }
    if (r.failed == 1 && r.error.tag == 1)
      return WasiTcpError_Eof(used);
    if (r.failed || !r.bytes.len || r.bytes.len > ask)
      return WasiTcpError_BindingError;
    memcpy(reply.data + used, r.bytes.data, r.bytes.len);
    used += r.bytes.len;
  }
  return (Result){0};
}

static Result connect_loopback(uint32_t socket, size_t port, Bytes request, Array reply) {
  uint32_t network = instance_network();
  StartReply start;
  // Flatten the IPv4 case, then pad to the width of IPv6.
  start_connect(socket, network, 0, port, 127, 0, 0, 1, 0, 0, 0, 0, 0, 0, &start);
  drop_network(network);
  if (start.failed)
    return start.failed == 1 ? WasiTcpError_Start(start.error) : WasiTcpError_BindingError;
  enum { WOULD_BLOCK = 8 };
  ConnectReply r;
  for (;;) {
    finish_connect(socket, &r);
    if (!r.failed)
      break;
    if (r.failed != 1)
      return WasiTcpError_BindingError;
    if (r.error != WOULD_BLOCK)
      return WasiTcpError_Finish(r.error);
    uint32_t pollable = subscribe_tcp(socket);
    block_tcp(pollable);
    drop_pollable(pollable);
  }
  Result result = exchange_bytes(r.output, r.input, request, reply);
  drop_output(r.output);
  drop_input(r.input);
  return result;
}

#else
typedef struct { uint8_t failed; SocketError error; } SocketOutcome;
IMPORT("sockets/types", "[static]tcp-socket.create")
void create_tcp_socket(uint32_t, SocketReply *);
IMPORT("sockets/types", "[resource-drop]tcp-socket") void drop_socket(uint32_t);
IMPORT("sockets/types", "[method]tcp-socket.connect")
void connect_tcp(uint32_t, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t,
                 uint32_t, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t,
                 uint32_t, SocketOutcome *);

#define TCP_SEND "[method]tcp-socket.send"
IMPORT("sockets/types", "[stream-new-0]" TCP_SEND) uint64_t new_request(void);
IMPORT("sockets/types", TCP_SEND) uint32_t send_tcp(uint32_t, uint32_t);
IMPORT("sockets/types", "[stream-write-0]" TCP_SEND)
uint32_t write_request(uint32_t, const uint8_t *, size_t);
IMPORT("sockets/types", "[stream-drop-writable-0]" TCP_SEND) void drop_request(uint32_t);
IMPORT("sockets/types", "[future-read-1]" TCP_SEND)
uint32_t send_result(uint32_t, SocketOutcome *);
IMPORT("sockets/types", "[future-drop-readable-1]" TCP_SEND) void drop_send_result(uint32_t);

#define TCP_RECEIVE "[method]tcp-socket.receive"
IMPORT("sockets/types", TCP_RECEIVE) void receive_tcp(uint32_t, InputPair *);
IMPORT("sockets/types", "[stream-read-0]" TCP_RECEIVE)
uint32_t read_reply(uint32_t, uint8_t *, size_t);
IMPORT("sockets/types", "[stream-drop-readable-0]" TCP_RECEIVE) void drop_reply(uint32_t);
IMPORT("sockets/types", "[future-read-1]" TCP_RECEIVE)
uint32_t receive_result(uint32_t, SocketOutcome *);
IMPORT("sockets/types", "[future-drop-readable-1]" TCP_RECEIVE) void drop_receive_result(uint32_t);

enum Transfer { MORE, ENDED, INVALID };
static enum Transfer tcp_progress(uint32_t status, size_t ask, size_t *used) {
  size_t n = status >> 4;
  uint32_t end = status & 15;
  if (n > ask || end > 1 || (!n && !end))
    return INVALID;
  *used += n;
  return end ? ENDED : MORE;
}

static Result send_request(uint32_t socket, Bytes request) {
  uint64_t pair = new_request();
  uint32_t future = send_tcp(socket, (uint32_t)pair);
  uint32_t writer = pair >> 32;
  size_t used = 0;
  enum Transfer state = MORE;
  while (used < request.len && state == MORE) {
    size_t room = request.len - used;
    size_t ask = room < LIMIT ? room : LIMIT;
    state = tcp_progress(write_request(writer, request.data + used, ask), ask, &used);
  }
  drop_request(writer);
  SocketOutcome r;
  uint32_t status = send_result(future, &r);
  drop_send_result(future);
  if (state == INVALID || status || r.failed > 1)
    return WasiTcpError_BindingError;
  if (r.failed)
    return WasiTcpError_Write;
  return used < request.len ? WasiTcpError_WriteClosed : (Result){0};
}

static Result receive_reply(uint32_t socket, Array reply) {
  InputPair pair;
  receive_tcp(socket, &pair);
  size_t used = 0;
  enum Transfer state = MORE;
  while (used < reply.len && state == MORE) {
    size_t room = reply.len - used;
    size_t ask = room < LIMIT ? room : LIMIT;
    state = tcp_progress(read_reply(pair.stream, reply.data + used, ask), ask, &used);
  }
  drop_reply(pair.stream);
  SocketOutcome r;
  uint32_t status = receive_result(pair.future, &r);
  drop_receive_result(pair.future);
  if (state == INVALID || status || r.failed > 1)
    return WasiTcpError_BindingError;
  if (r.failed)
    return WasiTcpError_Read(used);
  return used < reply.len ? WasiTcpError_Eof(used) : (Result){0};
}

static Result connect_loopback(uint32_t socket, size_t port, Bytes request, Array reply) {
  SocketOutcome r;
  connect_tcp(socket, 0, port, 127, 0, 0, 1, 0, 0, 0, 0, 0, 0, &r);
  if (r.failed)
    return r.failed == 1 ? WasiTcpError_Finish(r.error.code) : WasiTcpError_BindingError;
  Result sent = send_request(socket, request);
  return sent.error ? sent : receive_reply(socket, reply);
}
#endif

static Result TcpConnect_exchange(void *ctx, size_t port, Bytes request, Array reply) {
  if (!granted_peer(port))
    return WasiTcpError_Denied;
  SocketReply r;
  create_tcp_socket(0, &r);
  if (r.failed)
    return r.failed == 1 ? WasiTcpError_Create(r.error.code) : WasiTcpError_BindingError;
  Result result = connect_loopback(r.socket, port, request, reply);
  drop_socket(r.socket);
  return result;
}
