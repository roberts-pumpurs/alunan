# Types and inference

This chapter of the [Alunan language reference v1](README.md) covers
ordinary value parameters, local bindings, record constructors and
named callbacks over borrowed slices. [ADR 1207](../adr/1207-type-conformance.md)
traces the type checks at the call sites.

## Parameters and local bindings

An ordinary value parameter declares the type the checker expects
for its argument. A local annotation supplies the expected type for
the initializer. Without an annotation, the initializer determines
the local's type. Later uses cannot change it.

The [issue writer](../../examples/issue-api/src/json.alu) passes
`0` as the fifth argument of `writeJson` to omit the event ID.
The [caller checks](../../tests/conformance/types/check.py) change
how `issueJson` supplies that argument to `eventId: u64`.

| Source in `issueJson` | Type of the argument | Result |
| --- | --- | --- |
| Pass `0` directly. | `u64` | Accepted |
| Bind `let noEvent = 0;` and pass `noEvent`. | `usize` | Rejected at the argument |
| Bind `let noEvent: u64 = 0;` and pass `noEvent`. | `u64` | Accepted |
| Bind `let noEvent = 0u64;` and pass `noEvent`. | `u64` | Accepted |

The [integer literal rules](README.md#integer-types) give an unsuffixed
`0` the default type `usize` when it has no expected type. Even on
a 64-bit host, a `usize` value cannot stand in for a `u64` argument.

## Records and indexed reads

The [task planner](../../examples/task-index/src/index.alu) constructs
`Edge { target, at: start }`. The constructor names the record type.
Each initializer must match the declared field type. The shorthand
`target` means `target: target`. Both fields require `usize`.

In [`blocker`](../../examples/task-index/src/lib.alu), `edges: &[Edge]`
determines the type of `let edge = edges[i];`. The index has type
`usize` and the read copies one `Edge`. The field `edge.target`
has type `usize`. The next read, `state[edge.target]`, yields a
`u8` because `state` has type `Bytes`. The checker must
[prove both indices in bounds](../adr/0041-indexing-and-arithmetic.md).

## Generic calls and constructors

The [accessor](../../tests/packages/generic-types/src/hits.alu) declares
`fn value<T>(hit: Hit<T>) -> T`. The [accessor cases](../../tests/conformance/types/check.py)
check two ways to supply the type argument.

* In `fn index() -> u64 { value(Hit { line: 1, value: 7 }) }`, the
  expected result fixes `T` as `u64`. The argument must be a `Hit<u64>`,
  so the field initializer `7` takes type `u64`.
* In `let hit = Hit { line: 1, value: 7 };`, the constructor infers
  `Hit<usize>` from the default type of `7`. The later call
  `value(move hit)` can supply a `usize` result. If `index` declares
  a `u64` result, the checker rejects `move hit`. Annotating the
  binding with `Hit<u64>` restores the expected type.

The field `line` has the fixed type `usize` in both cases. See
[ordinary type parameters](../adr/0300-ordinary-type-parameters.md).

## Named callbacks

The [planner case](../../tests/conformance/types/check.py) uses a
smaller version of the [record slice fold](../adr/0301-copy-record-slices.md).

```alu
fn first<T: Copy>(items: &[T], read: fn(T) -> usize) -> usize {
    if items.len() > 0 { return read(items[0]); }
    0
}
```

The slice element type fixes `T` for each call. The named function
must accept that record and return `usize`. Both records implement
`Copy` and contain two `usize` fields. Their declarations give them
distinct types.

| Call | Type of `items[0]` | Required callback |
| --- | --- | --- |
| `first(rows, rowLimit)` | `Range` | `fn(Range) -> usize` |
| `first(edges, edgeTarget)` | `Edge` | `fn(Edge) -> usize` |

Both `first(rows, edgeTarget)` and `first(edges, rowLimit)` fail at
the callback argument. A related label identifies the function
declaration. Removing `: &[Range]` from the parameter `rows` fails
during parsing.

The same case rejects an `Edge` constructor in a slice that requires
`Range`, `false` in the `limit` field and a `u8` index in `items[0u8]`.

## Unsigned byte order

In the [search comparator](../../examples/search/src/paths.alu),
`let a = left[i];` and `let b = right[i];` bind two `u8` values.
Annotating `a` as `usize` fails at `left[i]`. The comparison
`a < b` uses unsigned order, so byte 127 precedes byte 128.

The [standalone caller](../../tests/conformance/types/paths.alu)
prints the earlier path in each pair. The [engine cases](../../tests/conformance/types/engines.py)
require these exact stdout bytes, with escapes for nonprinting bytes.
Both programs exit zero with empty stderr.

| Final comparison in `before` | Stdout |
| --- | --- |
| `a < b` | `src/\x7f\nsrc/a/f\n` |
| `a > b` | `src/\x80\nsrc/a/f\n` |

The second pair reaches the separate slash rule. It puts `src/a/f`
before `src/a-` in both programs.

## Run the cases

Set `ALUNAN` to an absolute compiler path. Run the [suite](../../tests/conformance/types/run.py)
from the checkout root with the [host build tools](../../tests/conformance/README.md).

```sh
ALUNAN="$PWD/target/debug/alunan" python3 -B tests/conformance/types/run.py
```

The suite checks the [v1 JSON report](../adr/0700-check-diagnostics.md)
from `alunan check --json`. It compares paths, messages
and zero-based, end-exclusive UTF-8 byte ranges for all labels.
The messages describe the current compiler.

The compiler remains experimental. Only the search comparison runs
in both the interpreter and native code. The writer, planner and
accessor cases stop at `check`. The cases cover a 64-bit host and
omit capturing callbacks, other trait bounds, WASI, boards and MLIR.
