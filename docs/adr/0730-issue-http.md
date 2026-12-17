# 0730. Read one issue request per connection

## Question

Can a PUT with two spellings of `If-Match` reach the edit handler?
Can the handler call the SQLite adapter?

```sh
rg -ni 'if-match|fn (parse|route)|decode\(' examples/issue-http/src
rg -n 'serve\(|parse\(|route\(|Route\.Edit|editJson' examples/issue-http/server/src
rg -n 'fn (decode|version)|let expected' examples/issue-api/src
```

Follow the [parser](../../examples/issue-http/src/lib.alu) through
the header checks before following [decode](../../examples/issue-api/src/routes.alu).
The route decoder sees one value per field. It cannot tell whether
another line supplied the same value. The parser must reject repetitions
before it loses that information. The
[fixture](../../examples/issue-http/server/src/fixture.alu) can reach
`Route.Edit` only after a complete frame and a successful decode.

## Decision

Keep the original request in the connection callback. Limit the head
to 4,096 bytes including the empty line. Allow another 1,024 bytes for
the [title](0720-issue-routes.md). The parser returns byte offsets.
The title occupies every byte after the empty line, including NUL and
line breaks. To find the credential, follow `authStart` and `authEnd`
back to that same request. The compiler
checks slice bounds. The caller must keep these bytes unchanged until
the handler returns.

`parse` distinguishes a partial frame from a malformed one. A complete
frame still needs `route`, which returns the original
`Result<Route, RequestError>`. A handler can consume that result without
parsing the fields again. Storing the route inside the request would
require a [payload enum](0511-record-payloads.md) in a record field,
which the compiler rejects.

Use the [issue request subset](../../examples/issue-http/README.md)
instead of sharing the [response parser](0500-http-response-framing.md).
The client can consume several responses from one read. Here the
parser rejects bytes already buffered after the declared body.
The server replies as soon as the declared bytes arrive. It cannot
detect extra bytes that arrive later without waiting for the client
to close its write side. It never dispatches a second request.
Clients pay for a new connection per operation.

The [connection callback](../../examples/issue-http/server/src/main.alu)
shares one [read deadline](0151-tcp-read-deadlines.md) across the head
and body. Each retry scans the accumulated bytes again. That costs
more work for a client sending one byte at a time, but the parser
needs no saved state between reads. The byte limit bounds each scan.
The [write deadline](0153-tcp-write-deadlines.md) covers both the reply
head and its JSON. On timeout or cancellation the callback returns
and the [provider](0083-scoped-streams.md) closes the connection.

## Process authority

```sh
rg -n 'serve\(|runTool' examples/issue-http/probes/serve-tool.alu
rg -n 'CHILD_SCOPES|let serving|cannot supervise' src/adr_0071_host_environments/mod.rs
rg -n 'serve_connections|s->done|close_stream' src/adr_0071_host_environments/network.c
alunan check examples/issue-http/probes/serve-tool.alu
```

The [probe](../../examples/issue-http/probes/serve-tool.alu) calls
`serve` directly from `main`. The [checker](../../src/adr_0071_host_environments/mod.rs)
follows callees of the connection callback and rejects `runTool` with
`a worker cannot supervise a child process`. The check applies even
without a call to `parallel`. The [dispatcher](0089-connection-scheduling.md)
can suspend one connection and run another on the same thread.
The [tool supervisor](0402-granted-tools.md) requires the launch
thread outside any connection callback. A tool grant cannot change
that rule.

The fixture uses no process authority. A service that uses the
[SQLite adapter](0710-issue-storage.md) must run the adapter outside
the callback. The listener grant determines the bind address.
The HTTP Host check grants no access and cannot restrict that bind.
