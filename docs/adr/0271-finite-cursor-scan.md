# 0271. Prove totality for a bounded cursor scan

Accepted for [automatic totality](0180-automatic-totality.md). This closes
the open scan in [ADR 0269](0269-usize-receiver-totality.md).

## Question

Why does the second call site in `scan` eventually stop returning bytes?
Could the caller see the old count after a successful pull?

```sh
file=tests/programs/fallible-finite-cursor.alu
rg -n 'left|src.next|move opt' "$file"
target/debug/alunan dump-lean --item scan "$file"
target/debug/alunan prove-lean --item scan "$file"
target/debug/alunan prove-lean --item scan --target wasm32-wasip2 "$file"
```

Follow each `.borrow 0` to its `.call`. The [machine](../../verification/Alunan.lean)
clears the owner's slot in `suspend`. On return, `returning` writes the
callee's field back to that slot. The graph omits field names. Match
the instruction spans to [the source](../../tests/programs/fallible-finite-cursor.alu)
to distinguish the first pull from the loop.

## Decision

[ADR 0278](0278-guarded-cursor-induction.md) now tries induction first.
This section describes the finite fallback and its original bound.

The [generator](../../src/adr_0110_verification/obligations/cursor.rs)
looks for a repeated call to a leaf function that returns a fallible
optional byte. A branch that compares the receiver field to a literal
and returns when the field is larger suggests a bound. For `left > 2`,
Lean checks zero, one and two separately. It checks every larger count
in one case with an arbitrary natural number plus three. That case
takes the error path before the subtraction.

The generator counts instructions and block exits. The caller has
35 steps outside the loop and 13 inside it. Each call adds 29 steps
for the body of `next`. The bound allows one initial pull and three
loop visits, two for bytes and one for exhaustion. That gives
`35 + 29 + 3 * (13 + 29) = 190` steps. Lean checks this bound against
the exported graph. A misplaced guard or a short bound can leave a
goal open.

The [proof](../../src/adr_0110_verification/obligations/cursor.lean)
records slot zero before each call. For every `Ok(Some(byte))`,
`advances` checks that the suspended owner slot is empty, the restored
count equals the callee's final count and that count is smaller than
before the call. `boundedScan` also checks that execution returns a
valid result without events. `total` uses that result for every input
that fits the target word. It makes no claim about which Boolean the
scan returns.

## Limits and checks

The finite proof grows with the literal bound. [ADR 0273](0273-cursor-induction.md)
limits the work spent splitting cases and proves a scan without an upper
guard by induction. With [three byte returns](0281-cursor-byte-paths.md),
the [test](../../tests/cursor-obligations.py) checks that the finite proof
handles a limit of two. Removing the guard leaves an open goal with
the input bound and both call sites.

Run `cargo build --locked` and `python3 -Bu tests/cursor-obligations.py`.
At both widths the test also proves a scan with a limit of four.
It rejects graphs that store the old count, return a byte forever
or move the same option twice.
