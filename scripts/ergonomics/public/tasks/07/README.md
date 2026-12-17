# Recover a store

Rebuild a key-value store after an interrupted write. Start with an empty
store and read the log from stdin. Each line ends in LF and uses single
spaces. Keys and values have 1 to 16 lowercase ASCII letters. The log
contains at most 64 records.

- `put KEY VALUE` sets or replaces a value.
- `del KEY` removes the key if present.
- `commit` applies all changes in the current transaction in log order.
  The next record starts a new transaction.

At EOF, discard the entire unfinished transaction. Even `commit` needs
its final LF to count. Write the remaining entries to stdout in ascending
key byte order, one `KEY VALUE` line per entry with a final LF. Exit 0.

Recover `examples/log.txt` to get `examples/store.txt`.
