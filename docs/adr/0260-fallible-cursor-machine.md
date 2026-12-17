# 0260. Follow a fallible byte cursor through the Lean machine

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).

## Question

Does inspecting the first byte and then moving the option advance the
cursor twice? How does the loop distinguish a zero byte from the end
of input? Where does a failed read leave the cursor?

```sh
file=tests/programs/fallible-finite-cursor.alu
rg -n 'fn next|left|next\(\)|&opt|move opt' "$file"
target/debug/alunan dump-ir "$file"
target/debug/alunan dump-lean --machine --item scan "$file"
```

In [scan](../../tests/programs/fallible-finite-cursor.alu), follow the
first call to `Counter.next` through the guard and the move. Both read
the same option. The next call is inside the loop. Each `?` can return
the original error before the option test runs.

## Decision

The [exporter](../../src/adr_0102_lean.rs) represents a mutable receiver
with one unrefined `usize` field as a cell. A receiver copy borrows the
cell by slot. The [machine](../../verification/Alunan.lean) clears the
owner slot when the callee starts. It restores the field on both success
and failure. Two loans of the same owner stop the machine. An assumed
reply cannot stand in for a mutable call.

The graph omits the record and field names. To find the final count,
follow `.borrow` to the parameter slot and inspect the frame before the
root returns. `program.run` discards that frame. `machine` keeps it on
the last edge.

The machine stores an optional byte as `Option Nat` and checks that
present bytes fit in eight bits. A payload read on `None` stops the
machine. Inspection leaves the option in place. The existing `.take`
instruction clears it. For a fieldless error enum, the graph records
the declaration name, ordered variant names and variant index. The
machine checks the index against the declaration. Propagation checks
the error family even when the success type changes from `Option<u8>`
to `Bool`.

## Evidence and limits

Run `cargo build --locked`, `cargo test --locked --test lean` and
`python3 -Bu tests/lean.py` with Lean 4.36.0. The [test](../../tests/lean.py)
checks that substituting the [driver](../../verification/cursor.alu.in)
for `main` preserves the graph of `scan`. The interpreter and native
executable check the same results and final counts as the
[kernel proofs](../../verification/CursorChecks.lean). The proofs use
the original graph with a limit of 128 steps per scan.

| Initial `left` | `scan` | Final `left` |
| --- | --- | --- |
| 0 | `Ok(false)` | 0 |
| 1 | `Ok(false)` | 0 |
| 2 | `Ok(true)` | 0 |
| 3 | `Err(Fault.Broken)` | 3 |

For input 2, `progress` checks each reply and restored count in order.
They are `Some(255)` at 1, `Some(0)` at 0 and `None` at 0. Replacing
the move with a copy breaks `consumed`. Decrementing before returning
`Fault.Broken` leaves the answer unchanged and breaks `failed`. All
three engines then observe a final count of 2.

These checks cover four inputs. The failure occurs on the first read.
[ADR 0269](0269-usize-receiver-totality.md) proves that a single
`Counter.next` call terminates for every valid count. [ADR 0271](0271-finite-cursor-scan.md)
checks progress in `scan`. [ADR 0272](0272-lending-cursor.md) supports
a two-field receiver with bytes and an offset. [ADR 0265](0265-reader-eof.md)
checks `Reader.ended` in the [I/O cursor](../../tests/programs/fallible-cursor.alu).
[ADR 0270](0270-scan-cleanup.md) checks its `scan` result and cleanup.
