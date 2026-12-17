# 0152. Check stream progress through helper calls

Status: Accepted for the prototype

## Question

Can the WebSocket client spin in its close loop without requesting
another byte? The loop calls a method that returns a frame step.

```sh
rg -n 'fn run|readPhase|readFrame|StreamInput.read|Step.Next|DeadlineReads' examples/websocket/src/frames.alu
rg -n 'StreamInput|DeadlineReads|readBefore' src/library/readExact.alu
rg -n 'StreamReads|on_success|failure_edge|stream_loop' src/adr_0045_termination.rs
```

Follow [Session.run](../../examples/websocket/src/frames.alu) through
`readPhase` to `readFrame`. The inner loop can repeat only after
`readFrame` checks the first read. The outer loop can repeat only after
`readPhase` succeeds. Follow the [handler](../../src/library/readExact.alu)
to find the socket operation. That extra lookup keeps the
[deadline choice](0157-websocket-message-deadlines.md) in one place.

## Decision

A stream loop can repeat only after a checked input request. A helper
can stand in for the request if every successful return requires one.
A helper can fail before reading. For example, the server can stop
while waiting for readiness. The caller must handle that failure
before repeating the loop.

The [checker](../../src/adr_0045_termination.rs) visits callees before
callers. For each helper it follows paths that have yet to establish
a successful read.

* Count a built-in read or a service operation with the read result
  type. A function parameter with the same signature can return a
  constant. Calling it supplies no evidence.
* A direct return can forward a request or a checked helper result.
  For `?` or a match on `Ok`, stop following the success edge of
  that request. Follow the failure edge. A local `attempt` can catch
  the failure and resume inside the loop.
* An explicit error return ends a path. A possible success without
  a checked request disqualifies the helper. Require at least one
  request to qualify.

Apply the same edge rule at the loop. Reject any path that reaches
the loop head again without a successful request. The compiler stores
the decision during checking. The generated program needs no counter.

The check establishes a request. A successful read can return zero.
The program still decides how to handle EOF. A service can keep
returning input forever, so the loop still requires
[Stall](0045-termination.md). The checker recognizes a request and
its test in the same basic block. Saving the result across a branch
can prevent it from recognizing a valid helper.

## Checks

Run `cargo test --locked --bin alunan stream`. The
[tests](../../src/adr_0045_termination.rs) accept a forwarded Boolean
result with an early error. They reject an early success, an error
converted to success, a discarded result and a caught failure that
can start the next iteration. Run `sh examples/websocket/verify-all.sh`
to exercise both loops with [TCP read deadlines](0151-tcp-read-deadlines.md#reading-frames).
