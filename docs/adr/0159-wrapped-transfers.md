# 0159. Preserve a transfer count and its cause in a wrapper

Status: Accepted for the prototype

## Question

A relay sends two bytes of a WebSocket payload and the next write
fails. How does it know which socket has the unfinished frame? What
happens if closing the other socket also fails?

```sh
rg -n 'enum DeliveryError|effect Peer|fn onMessage' examples/websocket/src/frames.alu
rg -n 'Upstream|DeliveryError.Forward|IncompleteWrite|FinishError.Cleanup' examples/websocket-relay/src/main.alu
rg -n 'SendFailure|sendAllWith' src/library/sendAll.alu
```

[Upstream.deliver](../../examples/websocket-relay/src/main.alu) sends
the reply on its captured downstream socket. It wraps the error with
`mapErr(DeliveryError.Forward)`. A send on the upstream socket keeps
the original error type. Follow the handler installation to find the
socket. The type identifies the operation, and the handler supplies
the stream.

The relay converts a failed forward into `Reply.IncompleteWrite`
before leaving the upstream scope. Even if TCP cleanup fails,
the relay leaves the downstream frame unfinished and closes the socket.
Appending a WebSocket close would put its bytes inside the payload.
The previous Boolean handler result discarded the write cause, so the
client also lost the distinction between a timeout and another failure
when sending a pong or close.

## Decision

Allow a variant with one field to wrap a declared two-field error.
The inner variant's first field can be a scalar, a scalar union or
a [fieldless enum](0165-nested-enum-fields.md).
The second field follows the [existing cause rules](0018-finish.md#keeping-a-payload-in-each-cause).
Both direct construction and `mapErr` retain the variant and both fields.
For example, the following value reports two confirmed bytes in the
failing [sendAllBefore](../../src/library/sendAll.alu) call.

```alunan
DeliveryError.Forward(SendFailure.Write(2, WriteError.TimedOut))
```

A frame can require separate calls for its header, mask and payload
chunks. The count belongs to one call. It cannot tell the caller where
to resume a frame. The [session](../../examples/websocket/src/frames.alu)
propagates the error and stops the exchange.

[Error resolution](../../src/adr_0043_refinement_aliases.rs) follows
aliases and union members before assigning widths. A wrapper needs
two payload words if any member needs both. The [native backend](../../src/adr_0039_native_backend/mod.rs)
stores the inner tag and variant in the first cause fields. The
first scalar union tag fits in four bits. The second word and its
tags stay in place. Unwrapping restores the original result. This
uses the existing WideResult layout and requires no allocation.

A wrapper cannot add a third word. Reject a pair inside another pair,
a nested pair with a variable error family in its first field, a further wrapper,
and recursive causes. The first 255 variant positions remain available
for nested variants with payloads. FinishError still needs space for
both operations and cannot use this rule to store a pair in either one.

## Checks

* Run `cargo test --locked wrapped_transfer` and `python3 tests/wasi.py`.
  [The fixture](../../tests/programs/wrapped-transfer.alu) puts the
  maximum u64 in each word in turn and alternates scalar union members.
  It reads a borrowed cause before moving the result. It also checks
  both outcomes when mapping a one-word error to a two-word wrapper.
* Run `sh examples/websocket/verify-all.sh`. The [client fixture](../../examples/websocket/client-close.c)
  expires a pong, an initiating close and a close reply between the
  header and mask. The client reports the timeout and the TCP close
  failure in order. The [relay fixture](../../examples/websocket-relay/partial.c)
  fails the write after two payload bytes. The peer checks the exact
  prefix through EOF with and without a second failure on upstream close.
