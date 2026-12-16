static int prepare_host(void) {
#ifdef ALU_PARALLEL
  const char *workers = getenv("ALUNAN_THREADS");
  if (!workers || strcmp(workers, "all"))
    return 0;
#endif
#ifdef ALU_CONNECT
  if (!endpoint(getenv("ALUNAN_CONNECT"), &remote))
    return 0;
#endif
#ifdef ALU_LISTEN
  if (!listen_at(getenv("ALUNAN_LISTEN")))
    return 0;
#endif
#if defined(ALU_NETWORK) || defined(ALU_OUTPUT)
  signal(SIGPIPE, SIG_IGN);
#endif
#ifdef ALU_NETWORK
  signal(SIGINT, request_stop);
  signal(SIGTERM, request_stop);
#endif
  return 1;
}
static int finish_host(int status) {
#ifdef ALU_LISTEN
  if (close(listener))
    return 2;
#endif
  return status;
}
