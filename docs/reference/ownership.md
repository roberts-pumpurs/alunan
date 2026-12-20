# Moves, loans and cleanup

```alu
use core::bytes::{copyBytes, equal};

struct Label { text: Bytes }

fn main() -> Int {
    let mut buf = [b'a'; 2];
    let label = Label { text: &buf[0..1] };
    let saved = move label;
    copyBytes(b"b", &mut buf[1..2]);
    if !equal(saved.text, b"a") { return 1; }
    copyBytes(b"c", &mut buf[0..1]);
    if equal(&buf[0..2], b"cb") { 0 } else { 2 }
}
```

Save as `label.alu` and run `alunan run label.alu`. Expect exit 0.
Widen the first write to `&mut buf[0..2]`. It now overlaps the byte that `saved.text` still needs.

## Check the store index

```alu
let Ok(entries) = rebuild(data, &mut index, alloc) else {
    if index.end == 0 { return 3; }
    return 1;
};
defer Sequence.free(move entries, alloc);
```

Check the [growth caller](../../examples/store-index/tests/growth/src/main.alu) from the repository root.

```sh
(cd examples/store-index/tests/growth && alunan check --locked)
```

[`rebuild`](../../examples/store-index/src/lib.alu) lends `&mut entries` to [`put`](../../examples/ordered-bytes/src/lib.alu) and transfers `move entry`.
The [builder](../adr/0630-store-index.md) frees the sequence on failure. On success the caller owns it.

## Moves

```alu
struct Label implements Copy { text: Bytes }
```

Change the declaration above and replace `move label` with `copy label`.
Now you can read both labels before the second write. Both views still point at the same bytes.

| [Try these edits](../../tests/conformance/ownership/moves.py) | Result |
| --- | --- |
| Use `label` after [`move label`](../adr/0013-moves-and-copies.md). | The old binding no longer owns the value. |
| Omit `move` and `copy`. | Structs require explicit transfer. A fresh value like `Sequence.empty()` has no previous owner. |
| Move a value in one branch and read it after the branches join. | Every path reaching the read must still own the value. Return early from the branch that moves it. |

Moving an [owned resource](../adr/0014-explicit-cleanup.md) transfers cleanup responsibility. Each normal exit, including `?`, must release or transfer it exactly once.

## Loans and last use

```alu
let Ok(last) = entryAt(&index, entries.items(), 4) else { return 1; };
let Ok(middle) = lookup(&index, entries.items(), data, b"c") else { return 1; };
```

[`entries.items()`](../adr/0380-typed-sequences.md) lends the initialized records. The returned offsets need no further access to `entries`.

Shared [borrows](../adr/0012-ownership.md) can overlap. A mutable borrow needs exclusive access.
Each loan lasts through the last use of any derived view on that path.
This permits the [disjoint writes](../adr/0055-disjoint-borrows.md) in `label.alu`.

Try moving the [growth caller's](../../examples/store-index/tests/growth/src/main.alu) write to `log[0]` before `exercise(data, alloc)`.
The [loan checker](../adr/0060-loan-analysis.md) points to the call and `&log[0..n]`.
See the [loan cases](../../tests/conformance/ownership/moves.py).

## Deferred cleanup

```alu
let first = String.concat(&["A"], alloc)?;
errdefer String.free(move first, alloc);
let second = String.concat(&[text], alloc)?;
Ok((move first, move second))
```

[`errdefer`](../adr/0051-error-cleanup.md) frees `first` if the second allocation fails.
On success both strings move to the caller.

```alu
let (first, second) = acquire(text, alloc)?;
defer String.free(move first, alloc);
defer String.free(move second, alloc);
```

[`defer`](../adr/0052-defer.md) reserves the final move for an infallible release. You can still borrow the value.
The function evaluates its result, runs reached releases in reverse order starting with the innermost scope, then delivers the result.

* [Remove `defer`](../../tests/conformance/ownership/moves.py) from the sequence example. The immediate free invalidates `entries.items()`.
* [Move a reserved owner](../../tests/programs/deferred-owner-moved.alu) and the checker points back to its release.
* [Use only `errdefer`](../../tests/programs/errdefer-leak.alu) and a successful exit must still account for the owner.

### Which strings does each exit release?

```sh
alunan run tests/conformance/ownership/cleanup.alu too long
```

[The arena](../../tests/conformance/ownership/cleanup.alu) fits `"A"` and `"B"`. Two arguments select `"BB"` instead.
Expect `full` and exit 1. [Swap the two releases](../../tests/conformance/ownership/cleanup.py) to change their order without changing output.

| Arguments | Path | Status | Stdout | Native releases | Native releases after swap |
| --- | --- | ---: | --- | --- | --- |
| None | Normal return | 0 | `A\nB\ndone\n` | 2 then 1 | 1 then 2 |
| `early` | Return after the first write | 0 | `A\ndone\n` | 2 then 1 | 1 then 2 |
| `too long` | Second allocation fails | 1 | `full\n` | 1 | 1 |

The [native probe](../../tests/native_arena.c) checks both request sizes,
each released address and its arena, and one reset with no live blocks.

## When cleanup can fail

```alu
fn session(stream: &TcpStream) -> Outcome needs NetReceive, NetSend, Stall, Suspend {
    let work = fetch(stream);
    let cleanup = quit(stream);
    match finish(move work, move cleanup) {
        Ok(flag) => match flag { Flag.On => Outcome.On, Flag.Off => Outcome.Off, },
        Err(FinishError.Work(_)) => Outcome.FetchFailed,
        Err(FinishError.Cleanup(_, _)) => Outcome.QuitFailed,
        Err(FinishError.Both(_, _)) => Outcome.BothFailed,
    }
}
```

In the [broadcast client](../../examples/broadcast/src/main.alu), using
`fetch(stream)?` would skip the protocol's QUIT exchange on failure.
Save both results and combine them with `finish`. Both calls can suspend,
so the signature shows `Suspend`. The surrounding `withConnection` then
closes the socket. If close fails, its cleanup error still carries the
session outcome. No destructor needs to start a task.

## Run the cases

```sh
ALUNAN="$(command -v alunan)" python3 -B tests/conformance/ownership/run.py
```

Run the [suite](../../tests/conformance/ownership/run.py) on a 64-bit host with [native tools](../../tests/conformance/README.md).
Rejected edits must exit 1 under `check --json` with exact [UTF-8 ranges](../adr/0700-check-diagnostics.md).

## Coverage limits

The interpreter exposes no release trace here. Its [allocator tests](../../src/adr_0004_allocation/tests.rs) count releases for [another pair](../../tests/programs/buffer-pair.alu).
These cases cover normal host exits, including returned errors. They omit aborts, cancellation, foreign destructors, WASI and boards.

[Language reference](README.md) · [Ownership checks](../ownership-correctness.md) · [ADR 1201](../adr/1201-ownership-conformance.md)
