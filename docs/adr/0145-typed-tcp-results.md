# 0145. Keep the visitor's result type across TCP cleanup

Status: Accepted for native outbound TCP

## Question

Did the WebSocket server send invalid text, did the client lose its
output pipe, or did closing the socket fail after a successful reply?

```sh
rg -n 'enum Exchange|fn connected|fn report|FinishError.Cleanup' examples/websocket/src/bin/command/mod.alu
rg -n 'SessionError|onMessage|Peer.deliver' examples/websocket/src/frames.alu
rg -n 'visit|finish' src/adr_0071_host_environments/connect.alu
```

The [client](../../examples/websocket/src/bin/command/mod.alu) used to return
1 for every failed exchange. Now follow the `Exchange` value out of
`connected`. Both success and a failed close carry that value to
`Exchange.report`. A broken pipe produces `OutputFailed`. A failed
close after a reply produces `Complete` and a separate socket error.
The caller writes diagnostics after the provider consumes the socket.

## Decision

Infer T from the visitor in the [library declaration](../../src/adr_0071_host_environments/connect.alu).
The [scope rules](0126-tcp-scope-results.md) still require NetConnect,
NetClose, Stall and the visitor's effects. [ADR 0147](0147-outbound-task-streams.md)
adds Suspend for connection setup. The visitor must exclude
escaping raises. The result is

```alu
Result<T, FinishError<T, ConnectError, SocketCloseError>>
```

Accept scalars, scalar unions and [fieldless enums](0127-fieldless-enums.md).
Both the pair of completed operations and [finish](0018-finish.md)
retain the enum's declaration. Even if two variants use the same byte,
a caller cannot compare them across enum types. Keep references, owners
and nested results out of this callback contract. The scope lends its
stream only until the callback returns.

The [resolver](../../src/adr_0036_compiler_architecture/resolve/instances.rs)
follows named, bound and forwarded visitors. Search for `visitor_result`
and `instantiate_visitor`. It checks one instance of each socket helper
per result type. Only the toolchain declarations in `connect.alu`
use this rule. Application functions still name the result of a callback
parameter. The call site omits T, so a reader has to follow the visitor's
signature to learn the type.

The [native backend](../../src/adr_0039_native_backend/mod.rs) calls
the visitor through its declared function pointer and packs success
as it would for `Ok`. The [provider](../../src/adr_0071_host_environments/network.c)
receives a Result, releases the slot and records the close outcome
separately. An enum needs no runtime type tag. A scalar union keeps
its member tag. The provider has no knowledge of the client's variants.

## Checks

* Run `cargo test --locked --test packages`. The [enum example](../../tests/library/finish-enum.alu)
  recovers the completed phase after cleanup fails in the interpreter
  and native code. Changing the enum of a TCP cleanup value, returning
  a byte view or adding an escaping panic fails during checking.
* Run `sh tests/linux.sh`. The [TCP fixture](../../tests/library/connection-errors.alu)
  uses the same scope with Int, two distinct enums, Float and a scalar
  union. A bound visitor returns through a forwarder. Another preserves
  its enum alongside the injected close error. The fixture also checks
  a negative fraction and the largest u64. The [nested example](../../tests/library/nested-streams.alu)
  keeps the outer stream live while two inner scopes return different
  Reply values. The outer callback returns Int.
* Run `sh examples/websocket/verify-all.sh`. The [driver](../../examples/websocket/verify.py)
  distinguishes EOF before a header from EOF inside a frame. It checks
  malformed frames, invalid text, oversized messages and broken stdout.
  The [fault client](../../examples/websocket/client-close.c) fails a
  send and reports an interrupted close. The caller reports both errors
  in order and exits with status 2. A close failure after successful
  delivery leaves the reply on stdout.
