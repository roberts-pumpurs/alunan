# 0149. Bind each native TCP grant to one address family

Status: Accepted for macOS and Linux

## Question

Can the relay listen on IPv6 and open an IPv4 connection when its
HTTP request names the host `upstream`?

```sh
rg -n 'serve|withConnection|requestUpgrade' examples/websocket-relay/src/main.alu
rg -n 'ALUNAN_LISTEN|ALUNAN_CONNECT' src/adr_0071_host_environments/{launch.c,bindings.rs}
rg -n 'endpoint\(|listen_at|IPV6_V6ONLY|connect_remote' src/adr_0071_host_environments/network.c
```

Yes. The [relay](../../examples/websocket-relay/src/main.alu) declares
NetAccept and NetConnect separately. The [launcher](../../src/adr_0071_host_environments/launch.c)
reads one endpoint for each role. Follow `serve` to the listener and
`withConnection` to the outbound address. The application supplies
`upstream` to the HTTP encoder after connecting. A source search finds
the two grants. The actual IP addresses come from the launch environment.

## Decision

This decision covers numeric calls. [ADR 0150](0150-resolved-tcp.md)
adds a separate named call with a list of numeric grants.

Accept `IPv4:port` and `[IPv6]:port` in ALUNAN_LISTEN and ALUNAN_CONNECT.
Brackets distinguish the port separator from colons inside an IPv6
address. Require a decimal port in 1 through 65535. Keep the existing
[stream lifetime and cleanup rules](0083-scoped-streams.md).

The [provider](../../src/adr_0071_host_environments/network.c) parses
each grant once. It uses `inet_pton` for the selected family and passes
the matching address length to `bind` or `connect`. No DNS lookup,
fallback to another family or interface lookup occurs. A grant names
one address in the host's network environment. The host chooses routes.

* A listener can bind `0.0.0.0` or `[::]` to accept connections on all
  interfaces in that family. An outbound grant needs a destination.
  The launcher now rejects `0.0.0.0` as a destination. Use `127.0.0.1`
  or `[::1]` for loopback.
* Require `IPV6_V6ONLY` before binding an IPv6 listener. If setting it
  fails, close the socket and unwind the launch. Reject IPv4-mapped
  IPv6 addresses on both roles, including `[::ffff:7f00:1]`. Use the
  IPv4 spelling to grant IPv4 access.
* Reject zone suffixes such as `%1`. The current grants carry no
  interface identity. Reject leading zeros in dotted decimal octets,
  including the IPv4 part of an IPv6 literal. In local tests macOS
  converted `::1%1` to `::1` and accepted `127.00.0.1`. Explicit checks
  keep the spelling rules consistent across the native targets.

A missing or invalid required grant returns status 2 before application
entry. `alunan explain --host` shows both forms for each reachable role.
The [binding table](../../src/adr_0071_host_environments/bindings.rs)
contributes to the [provider digest](../../src/adr_0074_trusted_declarations.rs)
for every target. The WASI and board records change with the table.
Neither target gains a network operation.

## Checks

Run `cargo test --locked --test packages` and `sh tests/linux.sh`.
The [launch fixture](../../tests/library/launch-order.c) checks the
IPv6-only option before binding. It substitutes a loopback address and
unused port for the wildcard so the test stays local. A failed option
must release the socket and then three directory grants in reverse
order. A malformed grant leaves just the three directories to release.

Run `sh examples/websocket/verify-all.sh` on arm64 macOS. The
[peer tests](../../examples/websocket/verify.py) run on both loopback
addresses. A Python server receives the HTTP Host field
`virtual.example` over the numeric destination. The
[relay tests](../../examples/websocket-relay/verify.py) run all four
pairs of address families. Twelve Alunan clients each check a distinct
1 MiB reply through each pair.
