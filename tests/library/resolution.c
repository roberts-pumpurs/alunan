#define _GNU_SOURCE
#include <arpa/inet.h>
#include <assert.h>
#include <errno.h>
#include <netdb.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int query, calls, releases, active = -1;
static struct addrinfo result[5];

static void finished(void) {
  assert(query == 7 && releases == 5 && calls == 5 && active == -1);
}

static int lookup_host(const char *name, const char *service, const struct addrinfo *hints,
                       struct addrinfo **out) {
  assert(!strcmp(name, "echo.test") && !service && hints->ai_socktype == SOCK_STREAM);
  assert(active == -1);
  if (++query == 1) {
    assert(!atexit(finished));
    return EAI_NONAME;
  }
  if (query == 2)
    return EAI_AGAIN;
  // The ungranted IP and the scoped address never qualify. The IPv4
  // duplicate must not cause another attempt before the IPv6 fallback.
  static struct sockaddr_in denied = {.sin_family = AF_INET};
  static struct sockaddr_in ip = {.sin_family = AF_INET};
  static struct sockaddr_in6 scoped = {.sin6_family = AF_INET6, .sin6_scope_id = 1};
  static struct sockaddr_in6 ip6 = {.sin6_family = AF_INET6};
  denied.sin_addr.s_addr = htonl(0x7f000002);
  ip.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
  ip6.sin6_addr = scoped.sin6_addr = in6addr_loopback;
  struct sockaddr *addresses[] = {(void *)&denied, (void *)&scoped, (void *)&ip,
                                  (void *)&ip, (void *)&ip6};
  for (int i = 0; i < 5; i++) {
    int family = addresses[i]->sa_family;
    result[i] = (struct addrinfo){
      .ai_family = family, .ai_addr = addresses[i],
      .ai_addrlen = family == AF_INET ? sizeof ip : sizeof ip6,
      .ai_next = i == 4 ? NULL : &result[i + 1],
    };
  }
  if (query == 3)
    result[1].ai_next = NULL;
  if (query == 7)
    raise(SIGTERM);
  *out = result;
  return 0;
}

static void release_host(struct addrinfo *list) {
  assert(list == result && active == -1 && ++releases == query - 2);
}

static int acquire_socket(int family, int type, int protocol) {
  assert(query >= 4 && query <= 6 && releases == query - 2 && active == -1);
  ++calls;
  assert(family == (calls == 2 || calls == 5 ? AF_INET6 : AF_INET));
  active = socket(family, type, protocol);
  assert(active >= 0);
  return active;
}

static int connect_peer(int fd, const struct sockaddr *addr, socklen_t len) {
  assert(fd == active);
  if (addr->sa_family == AF_INET) {
    const struct sockaddr_in *v4 = (const struct sockaddr_in *)addr;
    assert(len == sizeof *v4 && ntohs(v4->sin_port) == 81);
    assert(v4->sin_addr.s_addr == htonl(INADDR_LOOPBACK));
    if (calls == 1 || calls == 3) {
      errno = ECONNREFUSED;
      return -1;
    }
  } else {
    const struct sockaddr_in6 *v6 = (const struct sockaddr_in6 *)addr;
    assert(len == sizeof *v6 && ntohs(v6->sin6_port) == 81);
    assert(IN6_IS_ADDR_LOOPBACK(&v6->sin6_addr) && !v6->sin6_scope_id);
  }
  return 0;
}

static int release_socket(int fd) {
  assert(fd == active && !close(fd));
  active = -1;
  if (calls == 3 || calls == 4) {
    errno = EINTR;
    return -1;
  }
  return 0;
}

#define getaddrinfo lookup_host
#define freeaddrinfo release_host
#define socket acquire_socket
#define connect connect_peer
#define close release_socket
