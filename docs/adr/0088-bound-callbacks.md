# 0088. Bind immutable inputs to a scoped callback

Status: Accepted for the prototype

## Question

How does the WebSocket client send its selected message when the
network library supplies only a socket?

```sh
rg -n 'bind\(|fn connected|withConnection' examples/websocket/src/bin/client.alu
rg -n 'visit|TcpStream' src/adr_0071_host_environments/connect.alu
```

The [client](../../examples/websocket/src/bin/client.alu) binds four
inputs. The network library supplies the fifth. The function header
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
`visit(bind(inner, b'b', 17))` binds a byte and an Int. The callback
still needs the stream argument.

Accept byte literals, immutable names for those literals, Bytes input
parameters and the command argument view. An alias of a Bytes input
keeps its slot. A slice of a local array would need a loan through the
last invocation. Reject such slices, mutable bindings, exclusive
references and owners. Require an independent result and exclude
parameter refinements, file and allocator parameters until their
contracts can be remapped. Reject bound callbacks at parallel
and serve. Neither boundary has a rule for transferring the environment
to another worker or sharing it across live connection tasks.

The [checker](../../src/adr_0036_compiler_architecture/lower/callbacks.rs)
records the bound slots with the installation. The interpreter prepends
those slots on entry. The native backend generates a typed adapter
for each used function and bound argument count. The
[example](../../tests/bind.alu) forwards a bound function and calls it
three times. Only two calls print. A loop then binds its current index
on each iteration. Run `cargo test --locked scoped_callback_inputs`
to compare the two engines.
