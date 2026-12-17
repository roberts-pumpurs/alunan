#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/uio.h>

static int export_fd;
static struct stat export_file;

static int read_only_regular(int fd, struct stat *file) {
  int flags = fcntl(fd, F_GETFL);
  int excluded = O_ACCMODE | O_APPEND;
#ifdef __linux__
  excluded |= O_PATH;
#else
  excluded |= O_EVTONLY | O_EXEC;
#endif
  return flags >= 0 && (flags & excluded) == O_RDONLY && !fstat(fd, file) &&
         S_ISREG(file->st_mode);
}

static int transfer_grant(void) {
  const char *source = getenv("ALUNAN_HANDLE_EXPORT");
  const char *receiver = getenv("ALUNAN_HANDLE_IMPORT");
  const char *reader = getenv("ALUNAN_HANDLE_READ");
  if (!source || !receiver || !reader || strcmp(source, receiver) ||
      strcmp(source, reader) || strncmp(source, "fd:", 3) ||
      source[3] < '1' || source[3] > '9')
    return 0;
  char *end;
  long fd = strtol(source + 3, &end, 10);
  if (*end || fd <= STDERR_FILENO || fd > INT_MAX ||
      !read_only_regular((int)fd, &export_file))
    return 0;
  export_fd = (int)fd;
  return 1;
}

static int accept_read(int fd) {
  struct stat file;
  return read_only_regular(fd, &file) && file.st_dev == export_file.st_dev &&
         file.st_ino == export_file.st_ino;
}

static int transfer_pair(int pair[2]) {
  return socketpair(AF_UNIX, SOCK_DGRAM, 0, pair);
}

static int send_handle(int sender) {
  unsigned char version = 1;
  struct iovec payload = {&version, 1};
  union {
    struct cmsghdr header;
    unsigned char data[CMSG_SPACE(sizeof(int))];
  } control = {0};
  struct msghdr message = {.msg_iov = &payload, .msg_iovlen = 1,
                           .msg_control = control.data,
                           .msg_controllen = sizeof control.data};
  struct cmsghdr *header = CMSG_FIRSTHDR(&message);
  header->cmsg_level = SOL_SOCKET;
  header->cmsg_type = SCM_RIGHTS;
  header->cmsg_len = CMSG_LEN(sizeof(int));
  memcpy(CMSG_DATA(header), &export_fd, sizeof export_fd);
  ssize_t n = sendmsg(sender, &message, 0);
  return n < 0 ? errno : n == 1 ? 0 : EIO;
}

static int close_received(int fd) { return close(fd); }

static int release_pair(int pair[2]) {
  int failed = close(pair[0]);
  return close(pair[1]) || failed;
}

static Result read_received(int fd, Array dest) {
  return read_input(&fd, dest);
}

static Result receive_handle(int pair[2], Array dest) {
  unsigned char version = 0;
  struct iovec payload = {&version, 1};
  union {
    struct cmsghdr header;
#ifdef __APPLE__
    // Darwin can install even the rights omitted from a short control buffer.
    // A single macOS 27 rights message can carry 254 descriptors.
    unsigned char data[CMSG_SPACE(254 * sizeof(int))];
#else
    unsigned char data[CMSG_SPACE(sizeof(int))];
#endif
  } control;
  struct msghdr message = {.msg_iov = &payload, .msg_iovlen = 1,
                           .msg_control = control.data,
                           .msg_controllen = sizeof control.data};
  ssize_t n = recvmsg(pair[1], &message, 0);
  int error = errno;
  int failed = release_pair(pair);
  if (n < 0)
    return failed ? TransferError_ReceiveClose(error) : TransferError_Receive(error);
  int received = -1;
  int invalid = n != 1 || version != 1 || (message.msg_flags & MSG_TRUNC);
  if (message.msg_controllen > sizeof control.data) {
    message.msg_controllen = sizeof control.data;
    invalid = 1;
  }
  for (struct cmsghdr *h = CMSG_FIRSTHDR(&message); h;
       h = CMSG_NXTHDR(&message, h)) {
    size_t left = control.data + message.msg_controllen - (unsigned char *)h;
    if (h->cmsg_len < CMSG_LEN(0)) {
      invalid = 1;
      break;
    }
    if (h->cmsg_level != SOL_SOCKET || h->cmsg_type != SCM_RIGHTS) {
      invalid = 1;
      continue;
    }
    size_t bytes = h->cmsg_len < left ? h->cmsg_len : left;
    if (h->cmsg_len != CMSG_LEN(sizeof(int)) || h->cmsg_len > left)
      invalid = 1;
    for (size_t i = CMSG_LEN(0); i + sizeof(int) <= bytes; i += sizeof(int)) {
      int fd;
      memcpy(&fd, (unsigned char *)h + i, sizeof fd);
      if (received < 0)
        received = fd;
      else {
        invalid = 1;
        failed |= close_received(fd);
      }
    }
    if (h->cmsg_len > left)
      break;
  }
  int truncated = message.msg_flags & MSG_CTRUNC;
  int allowed = !truncated && !invalid && received >= 0 && accept_read(received);
  Result read = allowed ? read_received(received, dest) : (Result){0};
  if (received >= 0)
    failed |= close_received(received);
  if (truncated)
    return failed ? TransferError_TruncatedClose : TransferError_Truncated;
  if (!allowed)
    return failed ? TransferError_InvalidGrantClose : TransferError_InvalidGrant;
  if (read.error)
    return failed ? TransferError_ReadClose(read.value) : TransferError_Read(read.value);
  return failed ? TransferError_Close(read.value) : read;
}

static Result HandleExport_transfer(void *ctx, Array dest) {
  int pair[2];
  if (transfer_pair(pair))
    return TransferError_Pair(errno);
  int error = send_handle(pair[0]);
  if (error)
    return release_pair(pair) ? TransferError_SendClose(error) : TransferError_Send(error);
  return receive_handle(pair, dest);
}
