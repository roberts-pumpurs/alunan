# 0088. Bind immutable inputs to a scoped callback

Status: Accepted for the prototype

## Question

How does the WebSocket client send its selected message when the
network library supplies only a socket?

```sh
rg -n 'bind\(|fn connected|withConnection' examples/websocket/src/bin/{client.alu,command/mod.alu}
rg -n 'visit|TcpStream' src/adr_0071_host_environments/connect.alu
```

The [client](../../examples/websocket/src/bin/client.alu) binds the
[upgrade request](0155-bound-records.md#websocket-upgrade-requests)
and [message](0155-bound-records.md). The network library
supplies the third argument, a stream. The function header
lists the inputs in that order. A reader must follow the callback
argument to find the binding site. The first prototype passed the
command's argument vector through the network provider. That forced
a network API to depend on a particular launcher.

## Decision

In a callback argument, `bind(f, a, b)` supplies the first two
parameters of the named function f. The receiving function supplies
the rest on every invocation. Check the remaining signature, effects,
NoRaise and execution restrictions as for a named callback. The
binding lives only for the enclosing call. A forwarder can pass it
on. There is no stored function value or heap allocation.

Accept scalar literals and immutable scalar names, including locals.
Check each literal against the parameter type as in an ordinary call.
Each execution of a loop can bind a different value. In
[the socket test](../../tests/library/nested-streams.alu),
`visit(bind(inner, b'b', first))` binds a byte and a Reply. The callback
still needs the stream argument.

Accept byte literals, immutable Bytes names and the command argument
view. A Bytes name can refer to a local slice. Reject mutable bindings,
exclusive references and owners. Require an independent result and exclude
parameter refinements, file and allocator parameters until their
contracts can be remapped. Reject bound callbacks at parallel
and serve. Neither boundary has a rule for transferring the environment
to another worker or sharing it across live connection tasks.

## Local byte views

Can the client reuse its input buffer while the socket waits for a
reply? Search the [command](../../examples/websocket/src/bin/command/mod.alu)
for `readToEnd` and `binaryMessage`, then the [client](../../examples/websocket/src/bin/client.alu)
for `bind(connected`. Follow
`connected` to see which call sends the message. The loan lasts
through `withConnection`, including any suspension. The client used
to pass the view through a helper whose only job was to turn a local
into an input parameter.

Treat every captured byte view as an input to the enclosing call.
The [loan checker](../../src/adr_0060_loan_analysis.rs) includes it
when tracing uses across branches and loops and when checking
conflicting writes. A callback can run after a write through another
argument, so checking the view only when the caller binds it would
miss that conflict. The return sources of the enclosing call still
refer only to its explicit arguments. This rule can reject a call
that writes only after the last callback. Split those operations
into separate calls to show the order.

In [the forwarding example](../../tests/bind.alu), `visit` can
write bytes 2 and 3 while the callback reads bytes 0 and 1. Changing
the destination to `&mut buf[1..4]` overlaps byte 1. The caller can
write byte 0 again after `visit` returns.

## Execution and checks

The [checker](../../src/adr_0036_compiler_architecture/lower/callbacks.rs)
records the bound slots with the installation. The interpreter prepends
those slots on entry. The native backend generates a typed adapter
for each used function and bound argument count. The
[example](../../tests/bind.alu) forwards a bound function and calls it
three times. Only two calls print. A loop then binds its current index
on each iteration. Run `cargo test --locked scoped_callback_inputs`
to compare the two engines and `cargo test --locked callback_views`
to check conflicting writes. The [Polonius comparison](../../src/adr_0060_loan_analysis/reference.rs)
checks that clearing a buffer before a bound callback reports the
same access and loan in both analyses.
