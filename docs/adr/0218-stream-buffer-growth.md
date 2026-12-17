# 0218. Trace stream buffer growth and cleanup

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).

## Question

The first read returns `ab`. The next returns `c\na`. If the allocator
refuses the replacement, which bytes does `defer` release?

```sh
rg -n 'fn run|Input.read|pending|Output.line' examples/stream.alu
target/debug/alunan dump-lean --machine --item run examples/stream.alu
rg -n 'growBuffer|\.free |\.stdin |hostEntry' verification/Alunan.lean
rg -n 'refusal|cancelled|brokenPipe|observe' verification/Stream*.lean
```

Follow `run` through the two installed handlers into `search`. The first
append allocates two bytes. At the newline, the second append needs
three bytes and requests four. Follow the failure edge of `.propagate`
to `.free`, then `.retError`. The compiler distributes the single deferred
free across exits. Use the export's instruction map to find its source.

## Decision

Export the checked body of [run](../../examples/stream.alu), including
`search`, `report`, `matches`, `StandardInput.read` and `Terminal.line`.
The [machine](../../verification/Alunan.lean) keeps initialized bytes,
capacity and the allocation request number in each local buffer.
One allocator parameter can pass through each definition. The source
checker establishes allocator identity, ownership and borrow lifetimes.
The machine snapshots a shared byte view and consumes the owner on free.

`Program.hostEntry` takes ordered read replies, write outcomes and
allocation decisions. Missing, mismatched and unused replies stop the
run. The original fixed and ordered assumption APIs remain separate.
The host entry requires a graph without assumed calls.

A growing append requests the larger of the required length and twice
the capacity. Doubling saturates at the target word limit. Length
overflow returns `OutOfMemory` without a request. Success copies the
prefix, releases the old block if present and appends the new bytes.
Failure preserves the owner. Clear keeps the allocation for reuse.

The checked append is one instruction. Its growth event records the
request size, outcome and any released block. A reader must inspect
that event as well as cleanup events to find every release. The trace
cannot show intermediate copies or interleavings within an instruction.
An empty owner still runs cleanup and releases no block.

## Check

Run `cargo build --locked`, `cargo test --locked --test lean` and
`python3 -Bu tests/lean.py` with Lean 4.36.0 and a C compiler.

[StreamChecks](../../verification/StreamChecks.lean) checks up to 640
machine steps per run with the original 8,192-byte array. For pattern
`a`, the [reference](../../verification/StreamSpec.lean) splits `abc\na`
at the newline. All four interior cuts and the single data read must
report `abc`, then `a` at EOF. At cut two, successful growth releases
block one with `ab` and cleanup releases block two with `a`. Refusing
request one releases nothing. Refusing request two releases only block
one with `ab`. Both failures return `OutOfMemory` before any write.

Two more runs start with a single `a` in block one. If the next read
returns `ReadError.Cancelled`, `run` returns that error without calling
`Output.line`. If the next read returns EOF, `run` tries to write `a` once.
The writer rejects it with `WriteError.BrokenPipe`, which `run` returns.
Neither run delivers a line. Both release block one exactly once with
`a` still in it.

[tests/lean.py](../../tests/lean.py) compares all nine results and ordered
host events with the [interpreter](../../src/adr_0102_lean/stream.rs)
and [generated C probe](../../verification/stream.c). Each write records
the attempted bytes and whether the writer accepted them. Both probes
track live pointers by request number and check that none remain after
`run`. The C probe reads the initialized length at the two release sites
because the callback receives only a pointer. The comparison omits
internal handler requests and replies. The full machine path retains them.

The script changes the source four ways. Skipping clear joins the suffix
onto the first line. Clearing on a failed replacement loses `ab`. Clearing
before the cancelled read loses `a`. All three changes preserve the result.
Discarding the write error preserves the events but returns `Ok(true)`.
For each change, all three engines must agree on the counterexample and
Lean must reject the original claim.

## Limits

The new operations cover standard input and standard output lines,
local byte buffers, empty construction, shared views, clear, growing
append and free. Results admit `OutOfMemory` and the specific union
`ReadError | WriteError | OutOfMemory`. Buffer parameters, returned
owners, moves between bindings, fields, swaps, arenas, fixed-capacity
append, strings and multiple allocators remain outside this subset.

The checks assume exact requested capacities and synchronous host replies.
They omit command arguments, diagnostics, OS retries, partial writes and
terminal delivery. [ADR 0234](0234-partial-writes.md) checks partial
writes through the standard library's byte writer. The stream probes
inject both errors at the host callbacks.
Agreement on these inputs does not prove that the backends agree for
arbitrary streams, patterns, schedules or allocation failures.
