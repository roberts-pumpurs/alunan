# 0282. Enforce the loopback grant in the WASI host

Accepted for the optional Wasmtime 51.0.0 host. Extends
[ADR 0221](0221-wasi-loopback.md) and [ADR 0238](0238-wasi-loopback-streams.md).

## Question

Can a component that never reads `ALUNAN_WASI_CONNECT` dial port 8080
when the operator grants port 8081?

```sh
rg -n 'grant_loopback|inherit-network' src/adr_0071_host_environments/wasi.rs
rg -n 'grant\(|permits|socket_addr_check|tcp-socket.*bind' hosts/wasi-loopback/src/main.rs
rg -n 'probe|Finish|select.select' hosts/wasi-loopback/test.py
```

Check which executable starts the component. With `alunan run`, the
Wasmtime CLI inherits TCP access and the generated adapter checks the
peer. Import names alone cannot tell you the destination. With the
[standalone host](../../hosts/wasi-loopback/README.md), follow the
grant into `permits`. Wasmtime rejects the connect to 8080 even if the
component omits the adapter check.

## Decision

Parse one canonical `127.0.0.1:port` before loading the component. Use
that address for both the guest environment and the host callback.
Select the WASI bindings by the `wasi:cli/run` export. Both versions use
the same policy.

[Wasmtime's TCP implementation](https://github.com/bytecodealliance/wasmtime/blob/v51.0.0/crates/wasi/src/sockets/tcp.rs)
checks `TcpBind` before `TcpConnect` on an unbound socket. Permit
`0.0.0.0:0` for the system to choose a local address and ephemeral port.
An explicit bind to that address gives the callback the same arguments.
Reject imports of `tcp-socket.start-bind` and `tcp-socket.bind` before
instantiation, even if the guest never calls them. Permit `TcpConnect`
only for the granted IPv4 address and port. Deny every other socket use,
including listen and accept. Disable UDP and name lookup.

## Tradeoffs and limits

A [separate crate](../../hosts/wasi-loopback/Cargo.toml) keeps Wasmtime
and its lockfile out of the compiler build. Operators must build and
select the host themselves. Review the bind methods and callback semantics
when updating Wasmtime. Its [WASI 0.3 implementation](https://github.com/bytecodealliance/wasmtime/blob/v51.0.0/crates/wasi/src/p3/mod.rs)
is experimental. The grant limits destinations. It does not authenticate
the peer, limit the number of connections or bound guest CPU or memory.

## Evidence

Run the [local checks](../../hosts/wasi-loopback/README.md#check-both-targets-with-local-listeners).
On 0.2.12 and 0.3.3, the Alunan command and a rebuilt component without
an environment import each send 4,097 bytes and check a five-byte reply.
With a grant for another listener, the rebuilt component checks the
WASI access-denied code in `Finish`, 1 on 0.2.12 and 0 on 0.3.3.
Neither listener sees a connection. The test also checks missing and
malformed grants and explicit wildcard bind imports.
