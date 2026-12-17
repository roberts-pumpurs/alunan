# 0502. Check the requested authority before DNS lookup

## Question

The launcher grants `localhost:8080` and `127.0.0.1:8080`. Can the
[test client](../../tests/library/authority.alu) send a request for
`echo.test:8080` if both names resolve to the same address?

```sh
rg -n 'withResolvedConnectionTo|bind\(' tests/library/authority.alu
rg -n 'WithResolvedConnection|Resolve\.matches' src/adr_0071_host_environments/connect.alu
rg -n 'Resolve\.(matches|lookup)' src/adr_0071_host_environments/bindings.rs
rg -n 'resolver_grants|Resolve_matches|getaddrinfo|matches_grant|visit\(' src/adr_0071_host_environments/network.c
```

No. Follow the [wrapper](../../src/adr_0071_host_environments/connect.alu)
to the [native comparison](../../src/adr_0071_host_environments/network.c).
The mismatch ends the call before lookup, socket creation or entry to
the visitor. To check what the visitor sends, follow the arguments
captured by [bind](0088-bound-callbacks.md). The launcher's grants and
the system resolver's answers remain runtime inputs.

## Decision

Use `std::net::withResolvedConnectionTo` when the caller specifies the
destination. After checking the argument count, pass the same `Bytes`
value to the check and to the code that writes the HTTP Host field.

```alunan
let authority = argv[1];
let result = withResolvedConnectionTo(authority, bind(connected, request, authority));
```

The visitor receives the bound arguments followed by `&TcpStream`.
The call needs Resolve, NetConnect, NetClose, Stall, Suspend and the
visitor's effects. It returns the same [typed result](0145-typed-tcp-results.md)
as `withResolvedConnection`. That function remains available to clients
that leave the choice of name to the launcher.

The [launcher](../../src/adr_0071_host_environments/launch.c) validates
ALUNAN_RESOLVE and ALUNAN_CONNECT before entry. A missing or invalid
grant stops the program there. Supply the [granted ASCII name](0150-resolved-tcp.md)
with the same case, a colon and a decimal port from 1 through 65535.
Omit leading zeros even if the launcher supplied them. For a grant of
`localhost:8080`, the spellings `LOCALHOST:8080`, `localhost.:8080`,
`localhost:08080` and `localhost` all fail. The comparison covers every
byte, including embedded NULs.

A mismatch returns `Err(FinishError.Work(ConnectError.AddressDenied))`.
A match enters the existing named connection scope. Only the launcher's
name reaches the resolver. The provider still checks each address and
port against ALUNAN_CONNECT. If none qualify, the caller sees the same
denial. Reusing the error keeps existing matches valid but leaves the
caller unable to distinguish these two causes. Only setup can retry.
The visitor runs at most once, even if close fails.

The check cannot inspect the HTTP request or authenticate the peer.
The application must use the checked authority for each request and
check a new destination before following a redirect. HTTPS still
requires a separate certificate check.

## Checks

Run `cargo test --locked --test packages resolved_connection` to
exercise the [peer](../../tests/library/authority.py) and the
[resolver fixture](../../tests/library/resolution.c).
The first lookup must still return `NameNotFound` after the rejected
calls. Later calls cover address filtering, cancellation and close
errors. Run `sh tests/linux.sh` to give `echo.test` and `localhost`
the same loopback address. The peer
accepts each name under its own grant and checks that a mismatched
name leaves both listeners idle.
