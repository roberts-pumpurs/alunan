# 0289. Count releases across finite buffer histories

Accepted for [ownership correctness](../ownership-correctness.md).

## Question

If `pending` grows and clears many times before an allocation fails,
which block does the deferred free release?

```sh
rg -n 'pending|appendGrowing' examples/stream.alu
rg -n 'growBuffer|\.clear |\.free |Transition.apply' verification/Alunan.lean
rg -n 'growStep|Balanced|History|preserve|cleanup' verification/BufferHistory.lean
```

Follow both appends in [the loop](../../examples/stream.alu). Clear
keeps the allocation. Failure leaves the previous request and its
initialized bytes intact. To find every release, follow the growth
events as well as the final cleanup event. A successful replacement
can release a block before the function exits.

## Decision

Prove equations for [the machine's](../../verification/Alunan.lean)
`step` at each grow, clear and free instruction.
[BufferHistory](../../verification/BufferHistory.lean) numbers growth
events starting at one. A refusal consumes a number. Length overflow
and an append that fits consume none. Both successful append paths
store the old bytes followed by the new bytes.

For each request, `Balanced` adds the number of releases to the number
of live owners. The sum is one for a successful request and zero
otherwise. `preserve` proves this by induction over finite executions
on one buffer and keeps the second buffer unchanged. `cleanup` proves
that two consecutive frees in either order empty both slots and leave
exactly one release per successful request.

Start with two empty buffers and an empty trace, or establish the
invariant for the existing trace and owners. The owner slots must be
distinct. Each result needs a separate in-bounds slot. The instructions
must read the expected operands and receive an allocation reply when
needed. Intervening steps must preserve both slots and the trace.

The compiler still has to enforce ownership, borrowing and allocator
identity and put cleanup on each exit. The proof does not establish
that an exported program follows this path. Growth is one machine
step. The [physical tests](../../tests/support/arena_join.rs) still
cover copy order and address reuse on selected inputs.

## Check

Run `python3 -Bu tests/buffer_history.py` with Lean 4.36.0. The
[runner](../../tests/buffer_history.py) appends the proof to a temporary
copy of the machine so Lean can unfold private definitions. It audits
axioms and checks that edits to the operations break the corresponding
step equations. Omitting a replacement or cleanup release leaves the
instruction result unchanged but fails the check.
