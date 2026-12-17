typedef struct { Bytes key, value; } Variable;
typedef struct { Variable *data; size_t len; } EnvironmentList;
typedef struct {
  uint8_t failed;
  union { uint32_t socket; uint8_t error; };
} SocketReply;
typedef struct { uint8_t failed, error; } StartReply;
typedef struct {
  uint8_t failed;
  union {
    struct { uint32_t input, output; };
    uint8_t error;
  };
} ConnectReply;

IMPORT("cli/environment", "get-environment") void get_environment(EnvironmentList *);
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

static Result TcpConnect_exchange(void *ctx, size_t port, Bytes request, Array reply) {
  if (!granted_peer(port))
    return WasiTcpError_Denied;
  SocketReply r;
  create_tcp_socket(0, &r);
  if (r.failed)
    return r.failed == 1 ? WasiTcpError_Create(r.error) : WasiTcpError_BindingError;
  Result result = connect_loopback(r.socket, port, request, reply);
  drop_socket(r.socket);
  return result;
}
