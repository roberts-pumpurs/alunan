# 0045. Mark computations that may keep running with Stall

Status: Accepted

## Context

If every read and write finishes, can grep still run forever? Search
the [pilot](../../examples/grep.alu) for the loops and their exits.

```sh
rg -n 'Stall|fn (main|search|matches)|loop \{|while |Input.read|n == 0|\+= 1|Buffer.free' examples/grep.alu
```

Follow `main` to `search`. The two loops in `matches` count through
finite slices. The loop over a chunk stops at the read count. The
outer loop in `search` can receive one newline on every read, forever.
With the pattern `b"x"`, grep can keep scanning without printing or
growing the pending line. A zero count or an error lets it exit.

## Decision

The built-in effect `Stall` means a function may run forever, even
while doing useful work. Assume each service request returns and
suspended work resumes. Under those assumptions, read the signature
as follows.

| Signature | What the caller knows |
| --- | --- |
| `-> Bool` with no effects | The computation finishes and returns a Boolean. |
| `-> Bool needs Abort` | It returns a Boolean or ends the process. |
| `-> Bool needs Panic` or `-> Bool needs Raise<E>` | It returns a Boolean or transfers control to a handler. |
| `-> Bool needs Stall` | The computation may return a Boolean or keep running. |
| [`-> Never`](0046-never.md) | The call cannot return normally. |

[Abort](0047-abort.md), [panic](0048-panic-recovery.md) and
[typed raises](0049-typed-raise.md) describe distinct exits. None by
itself requires `Stall`. Combine the effects when a function also
has a path that may run forever.

Infer the requirement from the body. Require `Stall` on a returning
function when the compiler cannot establish termination for every
permitted input. Reject a loop that provably makes no progress even
when the function declares `Stall`. Loops need no annotations.

```text
fn search<A>(pattern: SearchPattern, alloc: &mut Allocator<A>)
    -> Result<Bool, SearchError> needs Input, Output, Alloc<A>, Free<A>, Stall

fn main<A>(argv: &[Bytes], alloc: &mut Allocator<A>) -> Int
    needs Input, Output, Diagnostics, Alloc<A>, Free<A>, Stall
```

A search for `Stall` finds both declarations. Follow the calls
to find the loop that explains the marker. In generic code also search
for effect parameters and follow the callback at the call site.

### How the compiler checks the declaration

Check each loop, recursive call and ordinary call independently.
Keep the source of each requirement, even inside a function that
declares `Stall`. Compare the combined requirements with the
[declared effects](0007-explicit-effects.md) after resolving callbacks
and handlers. Never add an effect to the signature automatically.

- Remove `Stall` from `search`. Reject its stream loop because
  nothing requires the reader to return zero eventually.
- Remove it from `main` alone. Reject the call to `search` even
  though `main` has no loops.
- Change `i += 1` to `i += 0` in `matches`. Reject the inner loop.
  The caller's permission cannot weaken the helper's guarantee.

The declaration lists possibilities. A function that finishes on
every path satisfies a signature that includes `Stall`.

### What the marker means

- A function with `Stall` can return normally. Its result type
  describes every value it returns. A returned `Err` counts as
  finishing. A server can run indefinitely or return a shutdown error.
- Without `Stall`, a single `Input.read` may still wait on a pipe.
  [`Suspend`](0005-suspension.md) says the task can yield. Neither
  property supplies a deadline. An implementation that spins in
  Alunan code must account for its own loop.
- Propagate `Stall` through calls, callbacks and installed handlers.
  A handler for `Input` can supply a finite test stream. The declared
  effect of `search` still applies. Reject attempts to handle
  `Stall` itself because there is no operation to intercept.
  Generate no runtime counter, handler slot or timeout.
- Preserve [ownership and cleanup](0014-explicit-cleanup.md) on every
  normal exit, including `?`. A live stream may keep `pending` for
  its entire run. The marker cannot excuse skipping `Buffer.free` when
  `search` returns. Cancellation remains a separate question.

### What must finish

A function used [inside a type](0044-pure-functions.md) must produce
a result for every input allowed by its contract. It must also be
deterministic and free of observable effects. Reject a dependency on
`Stall` even if one call happens to finish. A build step limit
controls compiler work. Finishing one evaluation establishes nothing
about all other inputs.

For the pilot, verify the loops in `matches` because `SearchPattern`
uses `validPattern`, which calls `matches`. Check that every path
returning to each loop test advances a bounded counter without
overflow. Check the inner loop independently before relying on
progress in the outer loop. The [experiment](../research/termination.md)
established both facts from the existing source.

For direct recursion, apply the same rule with a decreasing unsigned
argument and a base case. For example, after `n > 0`, a recursive
call on `n - 1` makes progress toward zero. Reject a cycle that relies
on its own termination promise. Treat unsupported cycles as unproved.
Keep the [initial restrictions on numeric helpers](0044-pure-functions.md).

### Loops that provably make no progress are compile errors

Reject a loop when the compiler can demonstrate a reachable execution
that repeats the same state indefinitely without observable progress.
Show the path into the cycle and the values that keep it there.
Adding `Stall` cannot clear this error.

For example, replace `end += 1` with `end += 0` in `search`. Let the
first read return one byte, `b"x"`. The guard `end < n` holds at
`0 < 1`. The byte is not a newline, so the scan skips the branch.
It reaches the same guard with the same offset and unchanged bytes.
No call inside that cycle can change the outcome.

```text
error: the chunk scan repeats at offset 0
    while end < n {      // end = 0, n = 1
        ...
        end += 0         // end stays 0
    }
    input byte b'x' skips the newline branch on every iteration
```

An unchanged counter alone is insufficient evidence. Another variable
could change the exit condition. The outer loop requests fresh input
and can get a different answer on each iteration. Even a long sequence
of identical reads cannot prove that the loop is stuck.

### When the checker cannot tell

Point to the loop or call and explain which value could fail to make
progress. Distinguish an actual repeated state from a proof that ran
out of time. A runtime function may declare `Stall` or make progress
clearer in ordinary code. Require no handwritten proofs. A function
used in a type must establish termination before the build succeeds.

### Progress in bounded loops

Search [the field scanner](../../tests/programs/loop-progress.alu)
for `while`, `+=` and `end =`. The scanner skips a backslash and the
next byte together when two bytes remain. It consumes one byte on
the other paths that repeat. The trimming loop counts down.

The compiler first looks for an unconditional `+=` or `-=` with a
positive literal. Every write to that counter must go in the same
direction. In [the stalled loop](../../tests/programs/subtract-assign-stalled.alu)
the handler subtracts the one the caller just added. Lending the
counter to a handler rules out this shortcut.

For the general proof the compiler reads `usize`, `u32` and `u64` counters
in guard order. It treats `i < n` as increasing `i` or decreasing `n`,
and `left != 0` as decreasing `left`. It compares the counters before
the guard with their values on every path back to the guard. The first
counter that changes must advance in its chosen direction. For example,
in `row > 0 || col > 0`, a decrease in `row` permits resetting `col`.
Arithmetic must still fit. A `break` or return owes no further step.

Run `cargo test --locked loop_progress` to check the scanner against
a Rust iterator on 5,461 byte strings, compare native output and verify
that the compiler erases the snapshots and comparisons. A zero proof
budget produces an inconclusive safety diagnostic.

### When either counter can grow

In [loop-progress-sum.alu](../../tests/programs/loop-progress-sum.alu),
search for `left -=` and `right -=`. Each arm consumes two units and
creates one. The total falls even when the first counter grows.

If the ordered comparison fails, the compiler asks whether one or
more iterations can return the guard counters to the same values.
Each unsigned counter has a finite range. An endless run would have
to repeat a tuple. Ruling out repetition proves termination without
computing a sum in the program.

The solver joins steps by the guard counters. Other values can differ
between those steps, so a possible repetition can still describe
an infeasible path. Report a failed proof in that case. The checker
still rejects some terminating loops, including cases with `Stall`.
Run `cargo test --locked loop_progress` and compare the
[64 variants](../research/termination.md#repeated-counter-states).

### Keeping a fixed target

In [seek](../../tests/programs/loop-progress-target.alu), search for
`i != target`. The counter increases below the target and decreases
above it. A step from 1 to 2 with target 3 cannot be followed by a step
from 2 to 1 with target 1. Keeping the target in the tuple rules out
this apparent cycle.

The same proof works for `!(line.len() == i)`. The length of a view
stays fixed. A buffer can grow or clear, so the checker does not use
its length as a fixed target. [Leaving the counter unchanged](../../tests/programs/loop-progress-target-stalled.alu)
or swapping two unequal counters still fails the progress check.
Run `cargo test --locked loop_progress`.

## Alternative and cost

Checking termination only for functions used in types would leave all
pilot signatures unchanged. It would also let a finite helper start
calling an unbounded consumer without exposing that change to readers
if the other effects already matched. Use the explicit marker because
that change matters in a source review.

The cost is that a terminating implementation the checker cannot
understand can force a signature change all the way to `main`. Record
which declarations change for bounded recursion, a callback and a
server. Reconsider the default if routine bounded code needs the marker.

## Checks for the prototype

1. Accept the original matcher. Change either increment to zero and
   reject the corresponding loop. Trace the dependency back to `SearchPattern`.
2. Require the marker on `search` and `main`. Compare a finite reader
   with the endless newline reader. Stop the latter in the test
   harness after a fixed number of requests.
3. Accept a recursive countdown without the marker. If a positive
   input leads straight back to the same call on unchanged arguments,
   reject the repeated state even with `Stall`. Pass a streaming
   function through a generic callback and check the caller's effects.
4. Give a handler its own unbounded loop. Require `Stall` at
   installation even when the handled function makes one request.
   Verify that an early read error still reaches the release.
5. Change `end += 1` to `end += 0` in `search`. Reject the inner loop
   despite the declared marker. Restore the increment and accept the
   stream loop. Force a proof timeout and verify that the checker
   reports no fabricated cycle.

## Mutual tail calls

Can [ping](../../tests/programs/mutual-tail.alu) reach zero through
`pong`? Search for both names. Each function tests zero and passes
`n - 1` to the other. The compiler finds the cycle in the call graph
and proves that every trip around it decreases the counter. For
[several counters](../../tests/programs/mutual-tail-tuple.alu), it
compares unsigned parameters in declaration order. A smaller first
counter permits resetting the second.

Run `cargo test --locked mutual_tail`. Both calls in
[the stalled cycle](../../tests/programs/mutual-tail-stalled.alu)
fail even with `Stall`. Changing one call to negate the answer leaves
work after the call and rules out a tail transfer.

The [stack experiment](../research/termination.md#mutual-tail-calls)
supports matching scalar parameter and result types. Members can
declare `Stall`. The current implementation rejects other effects,
callbacks and handler installations in the cycle. It also rejects
counter changes that it cannot prove decrease the tuple. Numeric
helpers used in types retain the restrictions in [ADR 0044](0044-pure-functions.md).

### Passing a counter unchanged

In [the three-function example](../../tests/programs/mutual-tail-forward.alu),
search for `relay(` and `step(`. Both calls pass `n` unchanged.
Only `step` can return control to `start`, and it passes `n - 1`.
Changing the Boolean cannot undo the decrease.

The checker builds a second graph of calls which can leave the
counters unchanged. A cycle in this graph can evade the required
decrease. For example, [the shorter cycle](../../tests/programs/mutual-tail-subcycle.alu)
can go straight back to `start` from `relay`. The decrement in
`step` cannot justify that path. The diagnostics identify both calls
on the shorter cycle.

### Computing a counter

In [the variable step example](../../tests/programs/mutual-tail-computed.alu),
search for `n - step`. The guard prevents underflow. The subtraction
preserves `n` when `step` is zero. The next function passes a saved
copy, and `finishStep` decreases `n` before calling `start` again.
[Changing that decrease to zero](../../tests/programs/mutual-tail-computed-cycle.alu)
breaks the proof.

First try to prove a strict decrease in declaration order. If that
fails for a mutual tail call, check whether the tuple can increase.
If it cannot, include the call in the graph of possible equalities.
A missing proof or a timeout still rejects the program. Check
reachability even when the argument names stay the same. In
[the unreachable call](../../tests/programs/mutual-tail-unreachable.alu),
an unsigned counter cannot be negative. [Changing the guard](../../tests/programs/mutual-tail-reachable.alu)
allows a cycle at zero.
A [disk proof](0038-cache-lifetime.md#mutual-tail-calls) can reuse
the classification of each call. The compiler checks the graph
against the current destinations on every revision.

Run `cargo test --locked mutual_tail` and the [graph comparison](../research/termination.md#reachability-before-cycle-detection).
The check treats each edge independently. It can still reject a cycle
whose guards cannot all hold on successive calls.
