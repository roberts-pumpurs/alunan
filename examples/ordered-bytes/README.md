# Index byte keys in sorted order

Add the [package](alunan.toml) to a sibling application's `alunan.toml`.

```toml
[dependencies]
ordered_bytes = { path = "../ordered-bytes" }
```

Import `use ordered_bytes::{Entry, Missing, delete, entryAt, find, put};`
and `use alloc::Sequence;`. Run `alunan check` in the application and
commit its updated `alunan.lock`.

## Keep the bytes and entries together

Each `Entry` stores two half-open ranges in the same `data: Bytes`.
The key occupies `keyStart..keyEnd` and the value occupies
`valueStart..valueEnd`. Either range can be empty. Keep the referenced
bytes unchanged at their original offsets. Check the bounds before slicing.

Start with `let mut entries: Sequence<Entry, A> = Sequence.empty();`
and `let mut live = 0;`. Update `live` after each successful change.
Only the first `live` slots belong to the index. Use the
[index functions](src/lib.alu) to change them. A deletion leaves a slot for
the next insertion, so `entries.len()` can exceed `live`.

## Change the index

- `put(data, &mut entries, live, move entry, alloc)` returns `Ok(n)` with
  the new count. An equal key replaces both ranges. If either range
  runs backwards or past the end of `data`, the call returns `Ok(live)`
  and changes nothing. If growth fails, `put` returns an `OutOfMemory`
  error and preserves the previous entries and count.
- `delete(data, &mut entries, live, key)` returns the new count.
  A missing key leaves the index unchanged.

If `live > entries.len()`, both calls leave the entries and count unchanged.

## Read the index

- `find(data, entries.items(), live, key)` searches by key.
- `entryAt(entries.items(), live, at)` reads a zero-based position.
  Keys sort by unsigned byte value. A prefix sorts before a longer key
  with that prefix, so the empty key comes first.

Both calls return `Ok(entry)` on a hit and `Err(Missing.Absent)` on a miss.

## Targets and effects

The package supports the interpreter and native builds. It has no
package dependencies and requests no host grants. The library checks
on `wasm32-wasip2` and `wasm32-wasip3`. Neither target can launch the
[test caller](tests/caller/src/main.alu) with an allocator argument.

Only `put` needs `Alloc<A>` and `Free<A>`. Pass the same
`alloc: &mut Allocator<A>` to every `put`. After you create the sequence,
schedule `defer Sequence.free(move entries, alloc);` so the caller frees
the storage even if a later `put` fails.
`delete`, `find`, and `entryAt` have no effects.

## Verify the package

Run these commands in this directory on a 64-bit host. Set `ALUNAN`
to the absolute compiler path. The [verifier](verify.py) copies the
library and caller to a temporary directory. It checks both engines,
refuses each native allocation in turn and checks the release order.

```sh
"$ALUNAN" fmt --check
"$ALUNAN" check --locked
(cd tests/caller && "$ALUNAN" fmt --check && "$ALUNAN" check --locked)
python3 -B verify.py "$ALUNAN"
```
