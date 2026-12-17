# Publish a store generation

Use [`store_publication::publish`](src/lib.alu) for the final step of
compaction. Pass the complete replacement log as `Bytes`. The library
checks every frame before it replaces `store.log`.

Hold exclusive writer access from before [`store::reopen`](../store/README.md#use-the-library)
through acknowledgement or recovery. Start with `Stop.End`. Verify
that the replacement preserves the same live keys and values. The
publisher cannot check that for you. Empty input replaces the file
with an empty log.

## Publish a prepared file

Run these commands in `examples/store-publication`. Set `ALUNAN` to the
absolute compiler path. Set `dir` to the absolute path of the managed
directory and `replacement` to a complete, verified file. Keep the
input stable. A failed producer can close a pipe at a valid frame
boundary and silently drop later transactions.

```sh
mkdir -p target
"$ALUNAN" build --locked --bin publish -o target/publish
ALUNAN_DIR_CREATE="managed:$dir" \
ALUNAN_DIR_RENAME="managed:$dir" \
ALUNAN_DIR_SYNC="managed:$dir" \
target/publish < "$replacement"
```

Check the [exit status](../../docs/adr/0650-store-publication.md#what-the-writer-knows)
before releasing the writer. Never retry automatically. Readers can
finish on the descriptor they already hold. Reopen the name to read
the new generation and compute fresh offsets.

## Verify publication

```sh
"$ALUNAN" fmt --check
"$ALUNAN" check --locked
python3 -B verify.py "$ALUNAN"
```
