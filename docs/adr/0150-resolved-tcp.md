# 0150. Grant name lookup separately from TCP access

Status: Accepted for macOS and Linux

## Question

If the WebSocket client asks for `localhost:8080` and the resolver
returns both loopback addresses, can the client connect to IPv4 first
and send the same message again over IPv6?

```sh
rg -n 'withResolvedConnection|withConnection|connected|requestUpgrade' examples/websocket/src/bin
rg -n 'Resolve.lookup|NetConnect.open' src/adr_0071_host_environments/bindings.rs
rg -n 'resolver_grants|matches_grant|with_resolved_connection|with_connection|visit\(' src/adr_0071_host_environments/network.c
```

The [named client](../../examples/websocket/src/bin/named.alu) can try
either address if the launcher grants both. The [provider](../../src/adr_0071_host_environments/network.c)
finishes the retry loop before calling `visit`. Follow the binding to
[connected](../../examples/websocket/src/bin/command/mod.alu) for the
first WebSocket write. A source search shows the two permissions.
To predict the first connection attempt, check the launch values and
the resolver's order on that host.

## Decision

Keep [numeric connections](0149-numeric-tcp-grants.md) as the default
for programs that import `withConnection`. Add
[withResolvedConnection](../../src/adr_0071_host_environments/connect.alu)
under `std::net`. It needs Resolve, NetConnect, NetClose, Stall, Suspend
and the visitor's effects. Only the named scope can request lookup.
The [link check](../../src/adr_0071_host_environments/linked.rs) admits
`getaddrinfo` and `freeaddrinfo` only for a reachable Resolve request.

The [launcher](../../src/adr_0071_host_environments/launch.c) validates
both grants before entering a program that can resolve a name.

* ALUNAN_RESOLVE names one host and decimal port in 1 through 65535.
  Use up to 253 ASCII characters for the host. Each dot-separated
  label has 1 to 63 letters, digits or internal hyphens. The last label
  must start with a letter. This excludes numeric address spellings.
* ALUNAN_CONNECT lists up to eight comma-separated numeric endpoints.
  This caps the provider at eight attempts and 64 bytes of endpoint
  pointers on the supported 64-bit targets. Numeric-only programs
  still accept one endpoint. In a program using both scopes, `withConnection` always
  selects the first endpoint and skips lookup.

Each named call asks the system resolver for TCP addresses. The host
controls search domains, caches, local files and network queries.
The HTTP Host field never supplies the lookup name. The provider
matches the address family, address bytes and requested port against
each grant. It skips scoped IPv6 answers. It retains distinct matching
grants in answer order and releases the host list before opening a
socket. The host controls the size of its temporary list.

A missing name returns `ConnectError.NameNotFound`. Other lookup
failures return `ResolutionFailed`. A successful lookup with no matching
grant returns `AddressDenied`. No socket opens in any of these cases.

Try each approved endpoint with a fresh socket. Each pending connect
can wait up to five seconds for readiness. Close a failed socket before moving
on. Stop on cancellation, failed close or failure to configure a
connected stream. If every attempt fails, return the last setup error.
Once the visitor starts, return its [typed result](0145-typed-tcp-results.md)
and any close error without retrying.

Lookup can block and allocate inside the host. The connection deadline
starts after lookup. A stop request during lookup waits for the host
call to return. The [checker](../../src/adr_0071_host_environments/mod.rs)
rejects named connections reachable from a `serve` callback because
one lookup would delay every other task on that worker. The
[relay](../../examples/websocket-relay/src/main.alu) uses numeric TCP.

## Checks

Run `cargo test --locked --test packages` and `sh tests/linux.sh`.
The [resolver fixture](../../tests/library/resolution.c) supplies
ungranted, scoped and duplicate answers. It checks release order and
cancellation. The [caller](../../tests/library/resolution.alu) checks
the result after refusal, fallback and two interrupted closes.

Run `python3 tests/native-imports.py` to check that a numeric client
cannot acquire resolver imports at link time. Run
`sh examples/websocket/verify-all.sh` for real localhost lookups
against the Alunan server and an independent Python peer on both
address families. The peer checks the separate HTTP Host field.
