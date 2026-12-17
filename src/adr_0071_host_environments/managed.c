// The launcher controls the path and its ancestors throughout the grant.
static const char *managed_root(const char *grant) {
  if (!grant || strncmp(grant, "managed:/", 9))
    return NULL;
  const char *root = grant + 8;
  return root[1] && root[strlen(root) - 1] == '/' ? NULL : root;
}
