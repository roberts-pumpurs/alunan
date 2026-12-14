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

Declare the built-in effect `Diverge` on a function when the compiler
cannot establish that it finishes for every permitted input, assuming
each service request returns and suspended work resumes. Infer the
requirement from the body. Write it once in the function signature.
Loops need no permissions or annotations.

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

### When the checker cannot tell

Point to the loop or call and explain which value could fail to make
progress. Distinguish an actual repeated state from a proof that ran
out of time. A runtime function may declare `Diverge` or make progress
clearer in ordinary code. Require no handwritten proofs. A function
used in a type must establish termination before the build succeeds.

A declaration covers the whole body. For example, if `end += 0`
replaces `end += 1` in `search`, a chunk containing only `b"x"`
leaves the scan at offset zero. The compiler can identify the
repeated state. The signature alone cannot tell whether the author
intended it. A diagnostic for a stalled counter is separate from
the effect check. For a compile-time guarantee, put the finite work
in an ordinary helper such as `scanChunk` that omits `Diverge`.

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
3. Accept a recursive countdown without the marker. Recurse on the
   same input and require it. Pass each variant through a generic
   callback and check the caller's effects.
4. Give a handler its own unbounded loop. Require `Diverge` at
   installation even when the handled function makes one request.
   Verify that an early read error still reaches the release.
5. Stall the chunk counter inside `search`. Keep both loop locations
   in the analysis. Move the scan into a helper without `Diverge` and
   require an error there. Restore the increment and accept the helper.
