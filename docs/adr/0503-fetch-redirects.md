# 0503. Follow HTTP redirects only within the requested origin

## Question

Suppose `fetch --follow GET localhost:8080 /docs/start` receives
`Location: http://LOCALHOST:8080/end`. Can it open another connection
if both names resolve to the same address?

```sh
rg -n 'Location|locationStart|locationEnd' examples/http-codec/src/head.alu
rg -n 'locationStart|redirectPath|withResolvedConnectionTo|Host:' examples/fetch/src
rg -n 'Redirect.save|handler (Capture|Reject)|fn (follow|seen|appendRedirect)' examples/fetch/src
rg -n 'WithResolvedConnection|Resolve\.matches' src/adr_0071_host_environments/connect.alu
rg -n 'getaddrinfo|matches_grant|visit\(|close_stream' src/adr_0071_host_environments/network.c
```

No. The [head parser](../../examples/http-codec/src/head.alu) records
the trimmed Location range in the retained head. Follow those offsets
in the [receiver](../../examples/fetch/src/main.alu) before the body
decoder can overwrite the head. For an absolute URL,
[`redirectPath`](../../examples/fetch/src/lib.alu) compares the bytes
between `http://` and the next slash with the original name and port.
The case change fails before another lookup.

The search for `Redirect.save` leads to two handlers. Follow the
`handle visit` calls to see which one runs. `Reject` leaves the usual
status check in charge. `Capture` copies the Location before the receiver
returns. This extra copy lets the same receiver handle both modes
without keeping the socket or its scratch buffer alive.

The only new input to the next request is a path with an optional query.
Trace the original authority to both the [connection check](0502-tcp-authority.md)
and the [Host field](../../examples/fetch/src/lib.alu). Each lookup can
return different addresses. The [provider](../../src/adr_0071_host_environments/network.c)
checks each candidate against the numeric grants.

## Decision

Keep the [original command](0501-fetch.md) strict by default.
With `--follow`, follow at most five redirects. Accept 301, 302, 303,
307, and 308. Keep HEAD as HEAD and use GET for both document modes.
This decision covers requests without an upload body.

Accept a path that starts with one slash, a relative path, or a path
after `http://` and the exact authority. Resolve a relative path against
the current directory. For example, `next` after `/a/b?q=/other/`
requests `/a/next`. A colon in the first relative segment can introduce
a scheme, so reject that segment. Reject network paths, credentials,
fragments, and query-only references. Reject whole `.` and `..` path
segments even when a dot is spelled `%2e` or `%2E`. Preserve escapes in
accepted paths and queries. This excludes valid references such as
`../next` but avoids a separate path normalization step.

Compare each proposed target with every earlier path and query,
including the command argument. Compare the bytes sent on the wire.
Different spellings can reach the same resource. The hop limit also
stops a server that returns a new spelling on every visit.

Keep the initial target in the argument vector. Store the resolved
targets in 81,925 bytes, one head's worth of space per redirect plus
one separator each. A NUL separates targets because an origin path
cannot contain that byte. A relative path can reuse a long directory
prefix. Reject the redirect if the combined targets exceed the buffer,
even when each Location fits in a response head.

Close the current stream before the next lookup. This costs a fresh
lookup and connection per redirect. It lets the client skip even an
unfinished redirect body. Each visit gets its own request and response
deadlines. The limit on visits does not bound time spent in DNS or
waiting for stdout. The final response follows the usual
[publication rules](0501-fetch.md).

## Checks

In `examples/fetch`, run `alunan test --locked` and
`python3 -B verify.py "$A"` with `A` set to the compiler path.
The [peer test](../../examples/fetch/verify.py) grants both loopback
ports. It checks every request in a five-redirect chain and waits for
the client to close each stream without sending the rest of the
redirect body. A denied target must leave both listeners idle after
the client exits. The listeners can detect another connection.
To check where the client rules out a lookup, follow the rejection
branches before `withResolvedConnectionTo`.
