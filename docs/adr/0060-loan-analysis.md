# 0060. Track loans on the shared graph

Status: Accepted

## Context

Can grep clear `pending` before it reports a complete line? Where
does it release the buffer if the write fails?

```sh
rg -n 'let line|pending\.bytes|report\(line|pending\.clear|defer|Buffer\.free' examples/grep.alu
```

Follow both arms that produce `line`. One takes bytes from the input
chunk. The other borrows `pending`. An unconditional clear above the
call can invalidate the second view. Follow `?` to the scheduled
release to answer the second question. Ending a borrow and consuming
an owner are separate obligations.

## Decision

1. Use the Polonius model of loans, origins and program points.
   A loan identifies a borrow. An origin collects the loans a
   reference can carry. A point identifies a position precise enough
   to distinguish the call and the clear in the same block.
2. Track loans on the [typed graph](0036-compiler-architecture.md)
   used by the interpreter. Follow derived views and every successor,
   including loop edges and error exits. Respect declared input
   dependencies across calls.
3. Check [mandatory consumption](0014-explicit-cleanup.md) separately.
   A buffer may have no live loans and still need a release or transfer.
4. For each possible conflict, use [established facts](0054-borrow-conditions.md)
   about branch choices and [byte ranges](0055-disjoint-borrows.md).
   Exclude the conflict only if the compiler proves it impossible.
   Keep the conflict when a proof is inconclusive. The access under
   review cannot supply its own justification.
5. Use `polonius-engine` as a reference in development for cases
   with shared semantics. Compare the conflicting access and loan.
   Test Alunan's extra rules independently.
6. Measure direct engine integration against our own analysis before
   choosing the production implementation. Include fact generation,
   checking and diagnostics for the same functions. Compare clean
   checks and single-function edits.
7. Build the compiler with stable Rust. Keep Rust compiler internals
   and nightly out of the build. The optional [nightly comparison](../research/conditional-borrows.md)
   tests how Rust treats the same examples.

## Costs and checks

An agent following a derived view may need to trace several bindings
to find the original borrow. A diagnostic should name the borrow,
the conflicting access and the later use that keeps the view live.
Show the missing relationship when a proof falls short.

Run the [Polonius probe](../research/polonius.md). Move the clear
above the call, read through a derived view and repeat a read on
the next iteration. Omit a dependency in the translation deliberately.
The reference engine can miss the error if both checkers receive
incomplete facts. Keep source examples with independent expectations.

The [constraint experiment](../research/borrow-constraints.md) tests
how much work to send to a solver. This decision leaves that choice
and the production dependencies open.
