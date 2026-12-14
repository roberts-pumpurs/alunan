# 0045. Mark computations that may keep running with Diverge

Status: Proposed

## Context

If every read and write finishes, can grep still run forever? Search
the [pilot](../../examples/grep.alu) for the loops and their exits.

```sh
rg -n 'fn (main|search|matches)|loop \{|while |Input.read|n == 0|\+= 1|Buffer.free' examples/grep.alu
```

Follow `main` to `search`. The two loops in `matches` count through
finite slices. The loop over a chunk stops at the read count. The
outer loop in `search` can receive one newline on every read, forever.
With the pattern `b"x"`, grep can keep scanning without printing or
growing the pending line. A zero count or an error lets it exit.

## Proposal

Try a built-in effect marker called `Diverge`. Require it when the
compiler cannot establish that the computation finishes for every
permitted input, assuming each service request returns and suspended
work resumes. Keep the [explicit signature rule](0007-explicit-effects.md).
The pilot would change two signatures.

```text
fn search<A>(pattern: SearchPattern, alloc: &mut Allocator<A>)
    -> Result<Bool, SearchError> needs Input, Output, Alloc<A>, Free<A>, Diverge

fn main<A>(argv: &[Bytes], alloc: &mut Allocator<A>) -> Int
    needs Input, Output, Diagnostics, Alloc<A>, Free<A>, Diverge
```

A search for `Diverge` would find both declarations. Follow the calls
to find the loop that explains the marker. In generic code also search
for effect parameters and follow the callback at the call site.
The checked-in pilot keeps its current signatures while this is open.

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

For direct recursion, try the same rule with a decreasing unsigned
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

A declaration covers the whole body. An accidental second infinite
loop inside `search` could go unnoticed. A separate `scanChunk` helper
without the marker would preserve an independent guarantee.

## Alternative and cost

Checking termination only for functions used in types would leave all
pilot signatures unchanged. It would also let a finite helper start
calling an unbounded consumer without exposing that change to readers
if the other effects already matched. Try the explicit marker because
that change matters in a source review.

The cost is that a terminating implementation the checker cannot
understand can force a signature change all the way to `main`. Before
expanding the rule, record which declarations change for bounded
recursion, a callback and a server. Reconsider the default if routine
bounded code needs the marker.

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
