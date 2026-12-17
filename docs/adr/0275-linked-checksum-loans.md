# 0275. Observe both loans to the linked checksum

Accepted for the reviewed byte probe on arm64 macOS.

## Question

Would `incrementSum(7u8)` detect a second call that passed a copy of
the updated array to Rust? No. Rust would still return 7 and 8.
The caller would return true.

```sh
rg -n 'incrementSum|before|bytes\[1\]' examples/rust-checksum/src/bin/reviewed.alu
rg -n 'def observe|observe_slot|observe_call|%copy|BRIDGE_SYMBOL' tests/rust-proof.py verification/rust/observe.c
rg -n 'def loans|allBytes|def trace|theorem samples|theorem linked' verification/rust
```

The [compiled caller check](0236-checksum-byte-arguments.md) follows
the stack address in LLVM. The [extraction check](0263-checksum-pointer-uses.md)
follows the pointer inside Rust. Neither records the address that the
linked caller passes to Rust.

## Decision

Keep the unmodified runs. For a separate test build, the
[runner](../../tests/rust-proof.py) instruments the same optimized
`incrementSum` body that Lean checks. After `llvm.lifetime.start`,
`observe_slot` saves the caller's base as a `uintptr_t` and reports the
allocation size. It takes the base from `alloca` so the test can detect
two calls that both use the same wrong address.

Follow the two calls through [observe_call](../../verification/rust/observe.c).
The runner sets `BRIDGE_SYMBOL` to the generated entry in the release
Rust archive. The wrapper forwards the pointer and length unchanged.
At entry and return the wrapper records the length and both bytes.
It reports 1 if the address equals the caller's base and 0 otherwise.
The return event includes the sum. The driver records the input and
the caller's Boolean result.

[Observed.samples](../../verification/rust/Observed.lean.in) checks
each complete sequence in input order. `Observed.linked` applies
`Native.allBytes` with one token and successive grants. It compares
the recorded events with the two decoded snapshots and the results of
the freshly translated bridge. The first call must return before
the second begins.

## Evidence

Run the [pinned proof](../../examples/rust-checksum/README.md#check-the-proof)
with Apple Clang 21.0.0, build `clang-2100.4.1.1`. Across 256 inputs,
all 512 calls matched the caller's two-byte range at entry and return.
For each byte `a`, Rust returned `a` for `[a, 0]` and `a + 1` for
`[a, 1]`. At 255 the second result was 256. Every comparison returned true.

The runner also copies the updated two bytes into a second stack
allocation and redirects only the second call. The byte snapshots,
lengths, 512 sums and 256 Boolean results stayed the same. The address
comparison failed at entry and return on every second call.
`Observed.linked` rejects that sequence for every input. Its axiom
dependencies were `propext`, `Classical.choice` and `Quot.sound`.

## Limits

The extra calls can change stack layout and optimization. To reproduce
the observation, follow the runner's LLVM edits and the wrapper as well
as the generated code. Trust the instrumentation, event encoding,
compiler, ABI and link. The wrapper observes the arguments it passes
to Rust and the result it receives. It cannot see inside native Rust.

Equal numeric addresses and lengths identify the observed range.
They do not establish pointer provenance or make a Lean token a
native allocation identity. We assume the storage stays live and
no other actor writes during either loan. We also assume native code
neither retains the pointer nor uses it after return.
Equal bytes at entry and return cannot rule out a temporary write.
The [Rust composition](0100_formal_verification/0113-rust.md) retains
its extraction and library assumptions.
