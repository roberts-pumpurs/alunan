# 0272. Check overlapping byte views in a lending cursor

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).
This extends the [mutable cursor](0260-fallible-cursor-machine.md).

## Question

Does the second pull on `abc` return `bc`? Does the final pull leave
`pairs.at` at 2?

```sh
file=tests/programs/lending-cursor.alu
rg -n 'fn next|self.at|Some\(&data|fn scan|pairs.next|view\[' "$file"
target/debug/alunan dump-ir "$file"
target/debug/alunan dump-lean --machine --item scan "$file"
target/debug/alunan dump-lean --machine --item Pairs.next "$file"
```

Follow `i` in [Pairs.next](../../tests/programs/lending-cursor.alu).
Both guards return before the store. A successful pull advances the
offset by one but slices two bytes starting at the old offset. In
`scan`, follow the loop back to the same call after the last use of
`view`. A mismatched byte returns immediately, before the next pull.

## Decision

The [exporter](../../src/adr_0102_lean.rs) recognizes a record with
two unrefined fields in order, `Bytes` and `usize`. It distinguishes
the local owner `.cursor` from the exclusive receiver `.cursorRef`.
Only the offset can change. An exported `Option<Bytes>` result must
borrow from one such receiver. The exporter rejects by-value parameters,
moves, shared or mixed access and assumed calls to `Pairs.next`.
[ADR 0276](0276-lending-cursor-reborrow.md) adds reborrows from an
exclusive cursor parameter.

The [machine](../../verification/Alunan.lean) clears the owner slot
in the suspended caller and restores both fields on return. Two
arguments that borrow the same owner stop the machine. The graph omits
record and field names. Follow `.borrow` to the owner slot and
`.setOffset` to the write. The [checks](../../verification/LendingChecks.lean)
read each reply and the restored record on the same return edge.

Immutable slices keep their contents as lists. An optional view can
therefore distinguish `Some([])` from `None` without carrying an address.
The checks establish the bytes and offsets. Pointer identity and
lifetimes stay outside the model. The [loan checker](../../src/adr_0060_loan_analysis.rs)
rejects a second pull while the first view is still in use, as
[ADR 0224](0224-iterators.md#stage-4-lending-byte-pairs) requires.

## Evidence and limits

Run `cargo build --locked`, `cargo test --locked --test lean` and
`python3 -Bu tests/lean.py` with Lean 4.36.0 and a C compiler.
The [test](../../tests/lean.py) replaces only `main` and checks that
the graph of `scan` stays identical. The interpreter and native
executable run the [driver](../../verification/lending.alu.in), which
checks the answers and calls `Pairs.next` separately to inspect the
views and offsets. Lean checks the original graph within 192 steps
per scan. All five answers agreed. A separate export of `Pairs.next` on
`abc` returned `bc` at starting offset 1 and `None` at 3.

| Input | Expected offset | Replies and restored offsets in the scan | Answer |
| --- | ---: | --- | --- |
| Empty | 0 | None at 0 | true |
| `a` | 0 | None at 0 | true |
| `abc` | 2 | `ab` at 1, `bc` at 2, None at 2 | true |
| `abc` | 1 | `ab` at 1, `bc` at 2, None at 2 | false |
| `abd` | 2 | `ab` at 1, `bd` at 2 | false |

Returning the first pair again when the second byte is `d` preserved
all five answers and offsets. Only `LendingChecks.mismatch` failed.
All three engines observed `ab` in place of `bd`.

The kernel checks the exported graph. The proof audit reported only
`propext` for the five scan theorems. The comparison tests the
exporter and both execution paths on these inputs. It does not prove
compiler correctness or termination for other inputs. The scan graph
excludes the suspension in the original `main`.
