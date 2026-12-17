static int prepare_host(void) {
#ifdef ALU_PARALLEL
  const char *workers = getenv("ALUNAN_THREADS");
  if (!workers || strcmp(workers, "all"))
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
#ifdef ALU_NETWORK
  // A blocking stream transfer must return to the cancellation check.
  struct sigaction action = {.sa_handler = request_stop};
  if (sigemptyset(&action.sa_mask) || sigaction(SIGINT, &action, NULL) ||
      sigaction(SIGTERM, &action, NULL))
    return 0;
#endif
#ifdef ALU_LISTEN
  if (!listen_at(getenv("ALUNAN_LISTEN")))
    return 0;
#endif
  return 1;
}
static int finish_host(void) {
#ifdef ALU_LISTEN
  return close(listener);
#else
  return 0;
#endif
}
