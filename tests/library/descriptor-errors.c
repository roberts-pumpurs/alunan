#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <unistd.h>

static int fault(const char *name) {
  return strstr(getenv("FAIL_TRANSFER"), name) != NULL;
}

static int before[64], imported = -1;

static void check_owners(void) {
  for (int i = 0; i < 64; ++i)
    assert(before[i] == fcntl(i, F_GETFD));
}

static int make_pair(int domain, int type, int protocol, int pair[2]) {
  assert(!fault("forbidden"));
  for (int i = 0; i < 64; ++i)
    before[i] = fcntl(i, F_GETFD);
  assert(!atexit(check_owners));
  if (fault("pair")) {
    errno = EMFILE;
    return -1;
  }
  return socketpair(domain, type, protocol, pair);
}

static ssize_t send_rights(int fd, const struct msghdr *message, int flags) {
  if (fault("send")) {
    errno = EIO;
    return -1;
  }
  struct msghdr m = *message;
  struct cmsghdr *h = CMSG_FIRSTHDR(&m);
  assert(h && h->cmsg_level == SOL_SOCKET && h->cmsg_type == SCM_RIGHTS);
  assert(h->cmsg_len == CMSG_LEN(sizeof(int)));
  int source;
  memcpy(&source, CMSG_DATA(h), sizeof source);
  assert(source == atoi(getenv("ALUNAN_HANDLE_EXPORT") + 3));
  if (fault("foreign"))
    source = atoi(getenv("OTHER_FD"));
  if (fault("missing")) {
    m.msg_control = NULL;
    m.msg_controllen = 0;
    return sendmsg(fd, &m, flags);
  }
  size_t count = fault("truncated") ? 4 : fault("extra") ? 2 : 1;
  union {
    struct cmsghdr header;
    unsigned char bytes[CMSG_SPACE(4 * sizeof(int))];
  } control = {0};
  m.msg_control = control.bytes;
  m.msg_controllen = CMSG_SPACE(count * sizeof(int));
  h = CMSG_FIRSTHDR(&m);
  h->cmsg_level = SOL_SOCKET;
  h->cmsg_type = SCM_RIGHTS;
  h->cmsg_len = CMSG_LEN(count * sizeof(int));
  for (size_t i = 0; i < count; ++i)
    memcpy(CMSG_DATA(h) + i * sizeof(int), &source, sizeof source);
  return sendmsg(fd, &m, flags);
}

static ssize_t receive_rights(int fd, struct msghdr *message, int flags) {
  if (fault("receive")) {
    errno = EIO;
    return -1;
  }
  ssize_t n = recvmsg(fd, message, flags);
  assert(n == 1);
  struct cmsghdr *h = CMSG_FIRSTHDR(message);
  if (fault("truncated")) {
#ifdef __APPLE__
    assert(h && h->cmsg_len == CMSG_LEN(4 * sizeof(int)));
    message->msg_flags |= MSG_CTRUNC;
#else
    assert(message->msg_flags & MSG_CTRUNC);
    assert(h && h->cmsg_len == CMSG_LEN(2 * sizeof(int)));
#endif
  }
  if (fault("payload"))
    message->msg_flags |= MSG_TRUNC;
  if (h)
    memcpy(&imported, CMSG_DATA(h), sizeof imported);
  return n;
}

static ssize_t read_import(int fd, void *dest, size_t count) {
  assert(fd == imported && !fault("foreign") && !fault("truncated"));
  assert((fcntl(fd, F_GETFL) & O_ACCMODE) == O_RDONLY);
  struct stat file;
  assert(!fstat(fd, &file));
  assert(pwrite(fd, "!", 1, file.st_size) == -1 && errno == EBADF);
  if (fault("read")) {
    errno = EIO;
    return -1;
  }
  return read(fd, dest, count);
}

static int release_fd(int fd) {
  assert(!close(fd));
  assert(write(2, "c", 1) == 1);
  if (fault("close")) {
    errno = EINTR;
    return -1;
  }
  return 0;
}

#define socketpair make_pair
#define sendmsg send_rights
#define recvmsg receive_rights
#define read(fd, dest, count) read_import(fd, dest, count)
#define close(fd) release_fd(fd)
