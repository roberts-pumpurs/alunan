# Read one value from a store

Run these commands in `examples/store-query`. Set `ALUNAN` to the absolute
compiler path. Set `dir` to the managed directory that contains
`store.log`, such as the directory from the [commit example](../store/README.md#run-one-transaction).

```sh
mkdir -p target
"$ALUNAN" build --locked -o target/query
printf %s new | ALUNAN_DIR_READ_Store="managed:$dir" target/query > target/value
```

Check the exit status before you use `target/value`. The commit example
stores the two bytes `00 ff` under `new`.

| Exit | Result | Stdout |
| --- | --- | --- |
| 0 | Found | Exact value bytes, possibly empty |
| 1 | Absent or deleted | Empty |
| 2 | Input, grant, allocation or I/O error | Discard all bytes |
| 4 | Corrupt log | Empty |

Supply one key on stdin through EOF, up to 65,535 bytes. Every byte
counts, including a final newline. Use `< /dev/null` for the empty key.
Keys and values can contain NUL and invalid UTF-8.

An incomplete final transaction leaves earlier transactions visible.
Use [replay](../store/README.md#interpret-the-result) to tell an
incomplete tail from a clean end. Each query scans the whole log and
rebuilds the index. Use one writer. The writer can append or replace
the file atomically. Never overwrite or truncate bytes a reader can
still access. See [ADR 0670](../../docs/adr/0670-store-query.md).

## Verify the reader

```sh
"$ALUNAN" fmt --check
"$ALUNAN" check --locked
python3 -B verify.py "$ALUNAN"
```
