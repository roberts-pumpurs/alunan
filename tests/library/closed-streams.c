#include <stdlib.h>
#include <unistd.h>

// Rosetta can reopen a descriptor closed by the shell on the executable.
// Establish the test's descriptor table after the loader has finished.
__attribute__((constructor)) static void close_streams(void) {
  const char *fds = getenv("TEST_CLOSED_STREAMS");
  for (; fds && *fds; ++fds)
    if (*fds < '0' || *fds > '2' || close(*fds - '0'))
      abort();
}
