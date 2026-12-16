# 0015. Keep callback cleanup in ordinary functions

Status: Accepted

## Context

If the first write in `scan` fails, who releases the two buffers?
Search [the comparison](../../tests/programs/chained-cleanup.alu).

```sh
rg -n 'fn (scan|scoped|using|withBorrow|finishPair)|close\(|Buffer.free|move pending' tests/programs/chained-cleanup.alu
cargo test --locked chained_cleanup
```

## Decision

Use [`defer`](0052-defer.md) when the owner stays in one scope.
When the caller needs to choose the work and release functions, pass
named callbacks to an ordinary helper. Keep `using`, `withBorrow` and
`finishPair` as names in the example. They need no compiler support.

In `scoped`, both release sites appear beside the work.

```alunan
defer Buffer.free(move left, alloc);
defer Buffer.free(move right, alloc);
scan(&mut left, &mut right)?;
Ok(())
```

A reader can follow either exit through the same two releases. The
declarations run in source order. The releases run in reverse order.

In `using`, the helper takes ownership. Its caller supplies `scan` as
`work` and `release` as `close`.

```alunan
let outcome = work(&mut left, &mut right);
close(move right, alloc);
close(move left, alloc);
(move outcome)?;
Ok(())
```

Follow `close` back to the call site and then to `release` to find
`Buffer.free`. This extra search buys the caller a choice of release
operation. Putting `?` on `work` would skip both releases on a write
error. The [cleanup check](0014-explicit-cleanup.md) rejects that edit.

Under the proposed [callback lifetime rules](0080-callback-lifetimes.md),
the result must remain valid after the temporary borrow ends. A count
or owned error can survive release. A slice into either buffer cannot.

Both callback effect parameters require [`NoRaise`](0050-explicit-propagation.md).
A panic or typed raise could otherwise leave the helper before the last
release. Each release returns `Unit`. The caller must supply the
callbacks' other effects. [Process abort](0047-abort.md) still ends the
process without cleanup.

## Writing the release last

`withBorrow` returns a `Pending` struct. Follow the two buffers through
the struct to `finishPair`, where the caller supplies the release.
Dropping `pending` leaves both owners outstanding. Reusing the old
bindings after constructing it also fails.

This form needs a new type and a second transfer. It also loses the
write error in the example. Struct fields cannot yet hold
`Result<Unit, WriteError>`, so `withBorrow` stores a Boolean. Use
`using` to preserve the error and keep both releases in the same helper.
Revisit a pending type if a program needs to transfer unfinished work
between functions.

## Results

The [interpreter](../../src/adr_0004_allocation/tests.rs) and
[sanitized native tests](../../tests/native_grep.rs) exercise five
outcomes for each of the three forms. They identify each allocation
by its contents or its original pointer.

| Outcome | Lines printed | Release order | Status |
| --- | --- | --- | ---: |
| First allocation fails | None | None | 1 |
| Second allocation fails | None | Left | 1 |
| First write fails | None | Right, left | 2 |
| Second write fails | `left` | Right, left | 2 |
| Both writes succeed | `left`, `right` | Right, left | 0 |

The [rejected edits](../../src/adr_0015_chained_cleanup.rs) also cover
duplicate and missing releases, a fallible release, a callback result
read after release and escaping control effects on both callbacks.

## Fallible cleanup

Keep both outcomes with [`finish`](0018-finish.md). Search
[the descriptor simulation](../../tests/programs/failed-close.alu)
for `let work`, `File.close` and `Combined.Both`. The work result
stays local until the close has run. The file moves into close even
if the read failed. When both fail, the caller receives both errors.
Run `cargo test --locked failed_close` to check one close attempt and
the survival of a replacement file in the same descriptor slot.
