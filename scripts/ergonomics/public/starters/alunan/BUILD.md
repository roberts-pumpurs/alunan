# Build

Run `alunan build --locked` in the project root. The command prints the
path to `target/<target>/solution/solution`.

## Runtime grants

Use the grants for your command. For directory grants, set each variable
to `managed:` followed by the absolute path of the working directory.

- Tree search uses `ALUNAN_DIR_READ_SearchRoot`, `ALUNAN_DIR_LIST`,
  `ALUNAN_DIR_INSPECT`, and `ALUNAN_DIR_DESCEND`.
- Issue edits use `ALUNAN_DIR_READ_Store`, `ALUNAN_DIR_CREATE`,
  `ALUNAN_DIR_RENAME`, and `ALUNAN_DIR_SYNC`.
- Job scheduling and HTTP use `ALUNAN_CONNECT` and `ALUNAN_RESOLVE`.
  Set both to the address argument.
- Broadcast uses `ALUNAN_LISTEN` with the address argument.

All three network commands can use `ALUNAN_THREADS=all`.
