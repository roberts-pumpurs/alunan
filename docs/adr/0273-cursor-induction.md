# 0273. Prove a cursor scan by induction on the restored count

Accepted for [automatic totality](0100_formal_verification/0103-obligations.md).
This covers the scan without an upper guard in [ADR 0271](0271-finite-cursor-scan.md).

## Question

If `scan` starts with a million bytes left, why does its second call site
eventually see `None`? Proving that each call returns still allows a cursor
that returns the same byte forever.

The [test](../../tests/cursor-obligations.py) changes the
[finite example](../../tests/programs/fallible-finite-cursor.alu) to use
this body for `next`.

```alu
if self.left == 0 { return Ok(None); }
self.left -= 1;
if self.left != 0 { return Ok(Some(255u8)); }
Ok(Some(0u8))
```

```sh
file=tests/programs/fallible-finite-cursor.alu
rg -n 'self.left|src.next|zero =' "$file"
rg -n 'Unbounded|left != 0' tests/cursor-obligations.py
dir=$(mktemp -d)
sed '/if self.left > 2/d;s/left == 1/left != 0/' "$file" > "$dir/Scan.alu"
target/debug/alunan dump-lean --item scan "$dir/Scan.alu"
target/debug/alunan prove-lean --item scan "$dir/Scan.alu"
target/debug/alunan prove-lean --item scan --target wasm32-wasip2 "$dir/Scan.alu"
```

Follow each `.borrow 0` to its `.call`. The graph uses slot numbers.
Use the instruction spans to distinguish the initial pull from the loop.
Search `rg -n 'suspend|returning|cellOwner' verification/Alunan.lean`
to see how the machine clears and restores slot zero.

## Decision

The [generator](../../src/adr_0110_verification/obligations/cursor.rs)
uses the two zero tests to choose an induction. The
[proof](../../src/adr_0110_verification/obligations/cursor_induction.lean)
runs the exported graph. At zero the initial call returns no byte. At
one it returns zero and the caller exits early. At `n + 2` the first
call returns 255. After 36 steps the caller reaches the loop with
`n + 1` left.

At the loop header, the receiver holds a natural number and the
accumulator holds a valid Boolean. All other slots can have arbitrary
contents. Zero takes the exhaustion path. For a positive count, Lean
checks both the last byte and the case with more bytes left. Each path
takes 16 steps in the callee and 13 in the caller. The induction
hypothesis applies only if the resulting frame has the predecessor
count and a valid Boolean.

Each `Scan.resume` requires [advances](../../src/adr_0110_verification/obligations/cursor.lean)
for the same steps. For every byte, Lean checks that the suspended owner
slot is empty, the restored count equals the callee's final count and
the restored count is smaller than before the call. A segment can end
at the next header only with no pending pull. It still needs a proof
for the remaining execution. `Scan.finish` requires a valid return
without events. `Scan.finite` joins these paths. `Steps.finite` supplies
the fuel for `program.run`. The theorem covers every input below the
target word limit and leaves the Boolean answer unspecified.

## Limits and evidence

This proof depends on the shape of the graph. The generator follows
one path past early returns and expects equal costs for both byte
returns. A different test such as `left != 3` needs another argument.
It leaves the fuel goal open with the input bound and both call spans.

[Guarded induction](0278-guarded-cursor-induction.md) handles a literal
upper guard before the generator tries a finite proof. The fallback
checks each count through the limit and one case above it. The
generator skips that proof when the number of cases times the fuel
per case exceeds 4,096. This budget admits the four-byte example at
`6 * 274 = 1,644`. Larger bounds can leave a terminating scan open.

The budget limits work. It does not predict whether Lean can finish
the proof. To reproduce the earlier failure, use revision `639af52`
and Lean 4.36.0 on the native graph. Replace `left > 2`
with `left > k` and `left == 1` with `left == k - 1`, substituting
integer literals for both thresholds. Lean proved the scan at `k = 4`.
At `k = 5`, `6` and `7`, Lean reached its recursion depth limit.
At `k = 8` the generator skipped enumeration because `10 * 442` exceeds
4,096. All four open cases returned status 2. Only the last one showed
the unsolved fuel goal directly.

Run `cargo build --locked` and `python3 -Bu tests/cursor-obligations.py`.
At 64 and 32 bits the test checks the full theorem type and replays
the proof against changed graphs. Lean rejects storing the old count,
storing one forever and following the byte edge on exhaustion. The test
also checks that `left != 3` leaves an open goal both without a guard
and with a limit of one billion.
