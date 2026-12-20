# Types and inference

```alu
fn missing(eventId: u64) -> Bool { eventId == 0 }

fn main() -> Int {
    let noEvent: u64 = 0;
    if missing(noEvent) { 0 } else { 1 }
}
```

Save as `event.alu` and run `alunan check event.alu`. Remove `: u64`
from the binding and try again. The call fails with `expected u64, found usize`.

## Parameters and local bindings

```alu
let noEvent = 0u64;
```

This change fixes the call. So does passing `missing(0)` directly.
A parameter or annotation gives a literal its expected type. An unannotated
local takes its type from the initializer. Later uses cannot change it.

The [issue writer](../../examples/issue-api/src/json.alu) passes `0`
for `eventId: u64`. Try the [same edits](../../tests/conformance/types/check.py).
[`usize` and `u64`](README.md#integer-types) stay distinct even on a 64-bit host.

## Records and indexed reads

```alu
struct Edge implements Copy { target: usize, at: usize }

fn edgeAt(target: usize, start: usize) -> Edge {
    Edge { target, at: start }
}
```

In the [task planner](../../examples/task-index/src/index.alu),
`target` abbreviates `target: target`. Both fields require `usize`.
Try `at: false` to see the field error.

```alu
let edge = edges[i];
if edge.target >= state.len() { return Err(PlanFailure.InvalidIndex); }
if state[edge.target] != b'D' { return Ok(i); }
```

[`blocker`](../../examples/task-index/src/lib.alu) copies an `Edge` from
`&[Edge]`, then reads a `u8` from `Bytes`. Each index requires `usize`
and [its own bounds proof](../adr/0041-indexing-and-arithmetic.md).

## Generic calls and constructors

```alu
struct Hit<T> { line: usize, value: T }
fn value<T>(hit: Hit<T>) -> T { hit.value }

fn index() -> u64 {
    let hit: Hit<u64> = Hit { line: 1, value: 7 };
    value(move hit)
}
```

Remove `: Hit<u64>`. The constructor now infers `Hit<usize>` from `7`.
The [accessor](../../tests/packages/generic-types/src/hits.alu) rejects
`move hit` because `index` must return `u64`.

Try replacing the body with `value(Hit { line: 1, value: 7 })`.
The result type now fixes `T` at the call, so `7` becomes `u64`.
The field `line` stays `usize`. See the [accessor checks](../../tests/conformance/types/check.py)
and [type parameter rules](../adr/0300-ordinary-type-parameters.md).

## Named callbacks

```alu
struct Edge implements Copy { target: usize, at: usize }
struct Range implements Copy { first: usize, limit: usize }

fn first<T: Copy>(items: &[T], read: fn(T) -> usize) -> usize {
    if items.len() > 0 { return read(items[0]); }
    0
}

fn edgeTarget(edge: Edge) -> usize { edge.target }
fn rowLimit(row: Range) -> usize { row.limit }

fn plan(edges: &[Edge], rows: &[Range]) -> Bool {
    let end = first(rows, rowLimit);
    first(edges, edgeTarget) < end
}
```

Change `rowLimit` to `edgeTarget` in the first call. The slice fixes `T`
as `Range`, so the callback must accept `Range` even though both records
contain two `usize` fields. The diagnostic points to the argument and
callback declaration. Try `items[0u8]` to see an index type error.
See the [planner checks](../../tests/conformance/types/check.py) and
[record slice fold](../adr/0301-copy-record-slices.md).

## Unsigned byte order

```alu
fn main() -> Int {
    if b'\x7f' < b'\x80' { 0 } else { 1 }
}
```

Expect status 0. Byte 127 precedes byte 128. In the
[search comparator](../../examples/search/src/paths.alu), `left[i]`
also has type `u8`. Binding it to a `usize` fails.

The [caller](../../tests/conformance/types/paths.alu) prints the earlier
path in each pair. The [engine checks](../../tests/conformance/types/engines.py)
distinguish the following outputs even though both exit zero.

| Final comparison in `before` | Stdout |
| --- | --- |
| `a < b` | `src/\x7f\nsrc/a/f\n` |
| `a > b` | `src/\x80\nsrc/a/f\n` |

The slash rule still puts `src/a/f` before `src/a-` in both runs.

## Run the cases

```sh
ALUNAN="$(command -v alunan)" python3 -B tests/conformance/types/run.py
```

Run the [suite](../../tests/conformance/types/run.py) from the checkout
root with [native build tools](../../tests/conformance/README.md).
It compares [JSON diagnostics](../adr/0700-check-diagnostics.md) including
zero-based, end-exclusive UTF-8 byte ranges. Only the search case runs
in both engines. The 64-bit checks omit capturing callbacks, other trait
bounds, WASI and boards. See [ADR 1207](../adr/1207-type-conformance.md)
and the [language reference](README.md).
