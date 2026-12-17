#ifdef ALU_BIND_STDIO
// Only inherited descriptors can back standard streams. A later open,
// socket or accept may reuse a number that was free at entry.
static int bind_inherited(int *fd, _Bool used, _Bool task_output) {
  if (used) {
    int status;
    do {
      status = fcntl(*fd, task_output ? F_GETFL : F_GETFD);
    } while (status < 0 && errno == EINTR);
    if (status >= 0)
      return !task_output || (status & O_NONBLOCK);
    if (errno != EBADF)
      return 0;
  }
  *fd = -1;
  return 1;
}
static int bind_standard_streams(void) {
  return bind_inherited(&input_fd, ALU_USE_STDIN, 0) &&
         bind_inherited(&output_fd, ALU_USE_STDOUT, ALU_TASK_STDOUT) &&
         bind_inherited(&diagnostics_fd, ALU_USE_STDERR, ALU_TASK_STDERR);
}
#else
static int bind_standard_streams(void) { return 1; }
#endif

static int prepare_host(void) {
#ifdef ALU_TRANSFER
  if (!transfer_grant())
    return 0;
#endif
#if defined(ALU_PARALLEL) || defined(ALU_SPLIT_WORKERS)
  const char *workers = getenv("ALUNAN_THREADS");
  if (!workers || strcmp(workers, "all"))
    return 0;
#elif defined(ALU_SINGLE_WORKER)
  const char *workers = getenv("ALUNAN_THREADS");
  if (!workers || (strcmp(workers, "one") && strcmp(workers, "all")))
    return 0;
#endif
#ifdef ALU_RESOLVE
  if (!resolver_grants(getenv("ALUNAN_RESOLVE"), getenv("ALUNAN_CONNECT")))
    return 0;
#elif defined(ALU_CONNECT)
  if (!endpoint(getenv("ALUNAN_CONNECT"), &remote, 0))
    return 0;
#endif
#if defined(ALU_NETWORK) || defined(ALU_OUTPUT)
  if (signal(SIGPIPE, SIG_IGN) == SIG_ERR)
    return 0;
#endif
#ifdef ALU_PUBLISH
  if (!publication_grant())
    return 0;
#endif
#ifdef ALU_LIST_DIR
  if (!list_grant())
    return 0;
#endif
#ifdef ALU_WALK_DIR
  if (!walk_grant())
    return 0;
#endif
#ifdef ALU_CHILD
  if (!child_grant())
    return 0;
#endif
#if defined(ALU_NETWORK) || defined(ALU_CHILD) || defined(ALU_SINGLE_WORKER) || \
    defined(ALU_SPLIT_WORKERS) || defined(ALU_PARTITION_WORKERS) || \
    defined(ALU_CUT_WORKERS) || defined(ALU_SHARED) || defined(ALU_WALK_TREE)
  // A blocking stream transfer must return to the cancellation check.
  struct sigaction action = {.sa_handler = request_stop};
  if (sigemptyset(&action.sa_mask) || sigaction(SIGINT, &action, NULL) ||
      sigaction(SIGTERM, &action, NULL))
    return 0;
#endif
#ifdef ALU_SHARED
  if (!attach_shared())
    return 0;
#endif
#ifdef ALU_LISTEN
  if (!listen_at(getenv("ALUNAN_LISTEN"))) {
#ifdef ALU_SHARED
    detach_shared();
#endif
    return 0;
  }
#endif
  return 1;
}
static int finish_host(void) {
  int failed = 0;
#ifdef ALU_LISTEN
  failed = close(listener);
#endif
#ifdef ALU_SHARED
  if (detach_shared())
    failed = 1;
#endif
  return failed;
}
