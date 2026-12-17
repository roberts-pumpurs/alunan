# 0270. Check cleanup and output across a fallible scan

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).
This extends the [reader check](0265-reader-eof.md).

## Question

When the second read cancels, does the loop release `ii` before the
read and keep `oo` alive until after `Stdout.line`?

```sh
file=tests/programs/fallible-cursor.alu
rg -n 'fn scan|defer|next\(|nextIsZero|Stdout.line' "$file"
target/debug/alunan dump-ir "$file"
sed '/^fn main<A>/,$d' "$file" > target/scan.alu
cat verification/scan.alu.in >> target/scan.alu
target/debug/alunan dump-lean --machine --item installed target/scan.alu
```

Follow the loop back to `src.next()?` in [scan](../../tests/programs/fallible-cursor.alu).
The compiler emits a separate free on each exit from the body. Follow
the failure edge of the second pull through the attempt to the
`Cancelled` arm. The final free follows the join of the match arms.
The graph uses slot numbers. Its source map links each free to the
defer that registered it.

## Decision

The [driver](../../verification/scan.alu.in) replaces only `main`.
Its exported root takes a reader, a mode and the allocator. It installs
`Script` around `scan`. The mode replaces the argument count. The driver
returns 5 or 6 if the handler's read count differs from the fixture's
expectation. Exporting `scan` alone leaves `Input.read` unbound.

The [exporter](../../src/adr_0102_lean.rs) decodes `Int` literals with
the target sign bit. The [machine](../../verification/Alunan.lean)
keeps signed values separate from unsigned scalars. It accepts values
in the signed 32-bit or 64-bit range for the selected target. Calls,
copies and returns preserve the value. The exporter rejects binary
operations on `Int`. The tests export both ends of each signed range
and reject values one past either end in Lean.

The attempt joins errors from reads, allocation and indexing. A
`copyResult` instruction requires the destination to include the
source error family. A success must also fit the destination payload.
This lets a bounds error cross from a byte result to a Boolean result.
The match tests the specific read variant or bounds error before the
catch-all arm.

## Evidence and limits

Run `cargo build --locked`, `cargo test --locked --test lean` and
`python3 -Bu tests/lean.py` with Lean 4.36.0 and a C compiler.

The suite checks all six theorems on both 64-bit and 32-bit graphs
and verifies the width in Lean. To inspect the 32-bit graph, remove
the driver’s `main` with the same `sed` command and add
`--target wasm32-wasip2` to `dump-lean`. That target has no launcher
for the driver’s argument list. Only the native run compares all three
engines.

Run `cargo test --locked --bin alunan scan_trace -- --ignored --nocapture`
to inspect cancellation in the original program without the driver.
The probe checks status 1, two allocation requests and no live blocks
on return.

The [checks](../../verification/ScanChecks.lean) require each run to
return within 256 steps. They compare the signed status, final reader
flag and complete event list. Each read requests a one-byte array
initialized to zero. Each allocation requests two bytes. Block 1 holds
`oo` and block 2 holds `ii` when their allocations succeed.

| Case | Reads | Releases and line requests in order | Status |
| --- | ---: | --- | ---: |
| Cancellation | 2 | Free 2, offer `cancelled`, free 1 | 1 |
| Exhaustion | 1 | Offer `end`, free 1 | 0 |
| Bounds error in body | 1 | Free 2, offer `body`, free 1 | 2 |
| Refuse outer allocation | 2 | Free 2, offer `cancelled` | 1 |
| Refuse inner allocation | 1 | Free 1 | 3 |
| Broken pipe at exhaustion | 1 | Offer `end`, free 1 | 0 |

The [interpreter](../../src/adr_0102_lean/stream.rs) and
[native probe](../../verification/scan.c) record allocation attempts,
released pointers by request number, initialized bytes, line requests,
write outcomes and status. Lean also sees cleanup of an empty owner
and each handler request and reply. The writer sees the bytes before
any newline or delivery. The runs cover these six host scripts.

[Two source changes](../../tests/lean.py) preserve status. Moving the
outer free before the match releases block 1 before `cancelled`.
Changing `body` to `BODY` changes the four offered bytes. All three
engines must agree on each changed trace. The kernel must reject the
original claim for each changed graph.
