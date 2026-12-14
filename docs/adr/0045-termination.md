# 0045. Mark computations that may keep running with Diverge

Status: Accepted

## Context

If every read and write finishes, can grep still run forever? Search
the [pilot](../../examples/grep.alu) for the loops and their exits.

```sh
rg -n 'Diverge|fn (main|search|matches)|loop \{|while |Input.read|n == 0|\+= 1|Buffer.free' examples/grep.alu
```

Follow `main` to `search`. The two loops in `matches` count through
finite slices. The loop over a chunk stops at the read count. The
outer loop in `search` can receive one newline on every read, forever.
With the pattern `b"x"`, grep can keep scanning without printing or
growing the pending line. A zero count or an error lets it exit.

## Decision

Use the built-in effect `Diverge` when a function can return but
termination for every permitted input is unproved. Assume each service
request returns and suspended work resumes. Infer the requirement from
the body. Write it once in the function signature. Loops need no
permissions or annotations.

Reject a proven stall even in a function that declares `Diverge`.
Intentional computation with no normal return needs a separate
contract. [ADR 0046](0046-never.md) proposes how to express it.

```text
fn search<A>(pattern: SearchPattern, alloc: &mut Allocator<A>)
    -> Result<Bool, SearchError> needs Input, Output, Alloc<A>, Free<A>, Diverge

fn main<A>(argv: &[Bytes], alloc: &mut Allocator<A>) -> Int
    needs Input, Output, Diagnostics, Alloc<A>, Free<A>, Diverge
```

A search for `Diverge` finds both declarations. Follow the calls
to find the loop that explains the marker. In generic code also search
for effect parameters and follow the callback at the call site.

### How the compiler checks the declaration

Check each loop, recursive call and ordinary call independently.
Keep the source of each requirement, even inside a function that
declares `Diverge`. Compare the combined requirements with the
[declared effects](0007-explicit-effects.md) after resolving callbacks
and handlers. Never add an effect to the signature automatically.

- Remove `Diverge` from `search`. Reject its stream loop because
  nothing requires the reader to return zero eventually.
- Remove it from `main` alone. Reject the call to `search` even
  though `main` has no loops.
- Change `i += 1` to `i += 0` in `matches`. Reject the inner loop.
  The caller's permission cannot weaken the helper's guarantee.

The declaration lists possibilities. A function that finishes on
every path satisfies a signature that allows divergence.

### What the marker means

- A function with `Diverge` can return normally. Its result type
  describes every value it returns. A returned `Err` counts as
  finishing. A server can run indefinitely or return a shutdown error.
- Without `Diverge`, a single `Input.read` may still wait on a pipe.
  [`Suspend`](0005-suspension.md) says the task can yield. Neither
  property supplies a deadline. An implementation that spins in
  Alunan code must account for its own loop.
- Propagate `Diverge` through calls, callbacks and installed handlers.
  A handler for `Input` can supply a finite test stream. The declared
  effect of `search` still applies. Reject attempts to handle
  `Diverge` itself because there is no operation to intercept.
  Generate no runtime counter, handler slot or timeout.
- Preserve [ownership and cleanup](0014-explicit-cleanup.md) on every
  normal exit, including `?`. A live stream may keep `pending` for
  its entire run. The marker cannot excuse skipping `Buffer.free` when
  `search` returns. Cancellation remains a separate question.

### What must finish

A function used [inside a type](0044-pure-functions.md) must produce
a result for every input allowed by its contract. It must also be
deterministic and free of observable effects. Reject a dependency on
`Diverge` even if one call happens to finish. A build step limit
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

### Proven stalls are compile errors

Reject a loop when the compiler can demonstrate a reachable execution
that repeats the same state indefinitely without observable progress.
Show the path into the cycle and the values that keep it there.
Adding `Diverge` cannot clear this error.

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
of identical reads cannot establish a stall.

### When the checker cannot tell

Point to the loop or call and explain which value could fail to make
progress. Distinguish an actual repeated state from a proof that ran
out of time. A runtime function may declare `Diverge` or make progress
clearer in ordinary code. Require no handwritten proofs. A function
used in a type must establish termination before the build succeeds.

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

1. Accept the original matcher. Stall either counter and reject the
   corresponding loop. Trace the dependency back to `SearchPattern`.
2. Require the marker on `search` and `main`. Compare a finite reader
   with the endless newline reader. Stop the latter in the test
   harness after a fixed number of requests.
3. Accept a recursive countdown without the marker. If a positive
   input leads straight back to the same call on unchanged arguments,
   reject the proven stall even with `Diverge`. Pass a streaming
   function through a generic callback and check the caller's effects.
4. Give a handler its own unbounded loop. Require `Diverge` at
   installation even when the handled function makes one request.
   Verify that an early read error still reaches the release.
5. Stall the chunk counter inside `search`. Reject the inner loop
   despite the declared marker. Restore the increment and accept the
   stream loop. Force a proof timeout and verify that the checker
   reports no fabricated cycle.
