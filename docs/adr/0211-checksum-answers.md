# 0211. Check each checksum answer against its call

Accepted for the [reviewed checksum](0183-rust-checksum-proof.md) on arm64 macOS.

## Question

When `incrementSum(255u8)` changes the last byte, what makes the
second call return 256? Could the first answer pass again?

```sh
rg -n 'incrementSum|checksum\(|bytes\[1\]' examples/rust-checksum/src/bin/reviewed.alu
rg -n 'replayEntry|Machine.answer|consume|returning' verification/Alunan.lean
rg -n 'fresh|increases|wrongCalls' verification/rust/{Reuse,Increment}.lean.in
(cd examples/rust-checksum && ../../target/debug/alunan dump-lean --locked \
    --bin reviewed --item incrementSum --assume rust::checksums::digest --machine)
```

Follow both calls through helper 1 to the same assumed instruction.
The store between the slices changes `[255, 0]` to `[255, 1]`. The
instruction alone cannot tell the visits apart. Read the ordered
arguments and results in [Increment.increases](../../verification/rust/Increment.lean.in).

## Decision

Keep `Program.run` for fixed answers, including the [swap](0204-checksum-reuse.md).
Use `Program.replay` for a list of calls in execution order. Each call
names the boundary, the argument values and one result. At an assumed
instruction the [machine](../../verification/Alunan.lean) checks the
next boundary and arguments against the graph and checks the result
against the declared type. Only an assumed event consumes a call.
A mismatch or missing call stops execution with the trace so far.
A root return with calls left over also gets stuck. A fuel limit can
still leave a running prefix.

The [export](../../src/adr_0102_lean/machine.lean) proves that the
endpoint of `replayMachine` equals `Program.replay` for every input,
call list and fuel bound. Both use the ordinary step rules. A proof
must now specify the order of calls on the path it claims.

For every byte `a`, apply the same Charon and Aeneas translation of the
generated Rust entry to two [loans](0187-checksum-loan.md). Keep the
token and length, and give the second loan a fresh identity. The two
results are `a` and `a + 1` as u32 values. Supply those results to the
exported graph and prove that it returns true with exactly those two
events in order. The proof uses the generated symbol in both events.

## Trust and checks

Replay checks the type of an answer. The translated Rust proof establishes
its value. Supplying 255 for the second call with the correct arguments
passes the type check and makes the caller return false. Repeating the
first argument list or omitting the second call stops after one event.
Reversing the calls stops before either event.

The graph contains byte lists. Assume the native pointer designates the
current initialized, contiguous allocation and that the bytes remain
stable during each call. Trust the loan checker, graph export, C wrapper,
native ABI, compilers, Charon extraction, Aeneas translation and library
models. The [stale grant proof](0204-checksum-reuse.md) concerns logical
identities. It cannot detect a dangling native pointer.

Run the [pinned check](../../examples/rust-checksum/README.md#check-the-proof).
It removes the store and requires the proof to fail. It also checks
the wrong calls above and audits the theorems for axioms outside
`propext`, `Classical.choice` and `Quot.sound`.
