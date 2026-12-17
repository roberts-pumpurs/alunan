# 0182. Check two suspended WebSocket connections against the fragment model

Accepted for observed native traces on macOS.

## Question

If both clients send the same bytes, could two successful echoes
hide a shared message buffer?

```sh
rg -n 'MessageState|readFrame|let mut message' examples/websocket/src/frames.alu
rg -n 'current_task|switch_task|mapping|munmap' src/adr_0071_host_environments/network.c
rg -n 'observed|shared|sent\[' tests/dispatch.py
rg -n 'separate|matchesStep|Follows|refines' verification/Dispatch.lean
```

[Session.run](../../examples/websocket/src/frames.alu) owns the array.
The fragment field lives in readPhase on the connection stack. Follow
the native dispatcher's context switch to see which task supplies the
stack and which array cursor it restores. Inspect the addresses passed
to readFrame. The task's reserved space alone cannot tell you where
the server actually writes.

## Decision

Add an [instrumented run](../../tests/dispatch.py) beside the
[single-connection replay](0148-tcp-transition-coverage.md). Compile
the server from `dump-c` with one available worker. Both sockets stay
open throughout eight completed frame reads. Start a text and a binary
message, interleave pings and empty continuations, finish binary first
and check both close replies. Wait for the dispatcher to regain control
before sending the next frame. Require a release for each completed task.

Read the task slot, descriptor, mapping bounds, actual array and fragment
addresses, fragment tag and used length after each readFrame. Count bytes
accepted by send on the selected socket and read that many at its peer.
The test knows which connection sent the frame. Check that the task
resuming from the call matches that connection and the one returning
to the dispatcher. The instrumentation depends on the generated call
shape. A changed shape requires reviewing the probes.

[Lean](../../verification/Dispatch.lean) checks that the two mappings
are disjoint, that the array and fragment lie within the respective
regions and that the bindings remain fixed. Each accepted step updates
only the selected model session. Check the observed state and both wire
directions against the [fragment model](../../examples/websocket/model/FragmentCases.lean).
The interleaving theorem then gives the original kind for both completed
messages. The checker uses the model's one-byte start and empty nonfinal
continuations. A different payload plan needs a different length check.

This is evidence about sampled executions. It trusts the probes, C
compiler and host. It cannot rule out transient changes between probes,
other schedules or cross-worker races. A [second run](0186-slot-reuse.md)
checks slot reuse. A completed frame
does not make the intervening instructions atomic.

## Check

After preparing the libraries for `tests/finite.py`, run
`python3 -Bu tests/dispatch.py`. Redirect the second array to the
first. Require identical replies and rejection by the storage check.
In a separate build make the binary constructor emit text. Reject
that execution with both mappings still separate.
