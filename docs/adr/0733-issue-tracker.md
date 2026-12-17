# 0733. Serve issue edits from one launch thread

## Question

Two clients send `PUT /issues/1` with `If-Match: "1"`. One sends the
title in two writes. Can the tracker apply a partial request or pass
the losing title to the edit callback?

```sh
rg -n 'Step\.More|authorize|handleDecoded|Response\.Edited' examples/issues/src
rg -n 'authEnd|Step\.More|fn route' examples/issue-http/src
rg -n 'Access\.|Route\.Edit|editJson' examples/issue-service/src
rg -n 'UPDATE issues|INSERT INTO events' examples/issue-storage/adapter.py
rg -n 'on_edit|127\.0\.0\.1|ALUNAN_' examples/issues/transport.py
```

Follow the [parser](../../examples/issue-http/src/lib.alu) through the
body length check. A short body returns `Step.More` before the
[tracker](../../examples/issues/src/main.alu) can dispatch the edit.
Once the body arrives, the tracker checks the credential in that same
buffer. The [handler](0731-issue-service.md) requires editor access.
[SQLite](0710-issue-storage.md) compares the version during the update
and saves the winning snapshot in the same transaction. The loser
receives HTTP 412. Only `Response.Edited` supplies bytes for delivery.

## Decision

Keep the [restriction on child supervision](0730-issue-http.md#process-authority)
in connection callbacks. A trusted [Python launcher](../../examples/issues/transport.py)
owns the loopback socket. One Alunan process owns the session pair and
handles requests on the launch thread. Starting Alunan for each request
would replace the pair on every connection.

The launcher binds only to `127.0.0.1`. It grants `ALUNAN_TOOLS=1`,
the absolute [adapter](../../examples/issue-storage/adapter.py) path as
`ALUNAN_TOOL_issue_store` and `ALUNAN_ARGV_issue_store=all`.
The working directory selects the database. The launcher rejects a
symlink, another owner's directory or access for group or others.
The caller must trust the parent path and the contents of the directory.
Reuse that directory to keep issues and events. Both [temporary roles](0732-issue-sessions.md)
expire after five minutes. Restart discards both immediately.

## Private pipes

The launcher writes `issues/2` followed by LF before the tracker issues
credentials. This keeps an accidental launch with empty input quiet.
The greeting identifies the protocol version. The launcher must still
provide private pipes. It reads two 31-byte authorization values from
the child's standard output, reader first.
Each subsequent exchange uses unsigned two-byte lengths in network
byte order.

| Direction | Bytes |
| --- | --- |
| Launcher to tracker | Length and 1 to 5,120 bytes of the request so far. |
| Tracker to launcher | `M` asks for more input. No other bytes follow. |
| Tracker to launcher | `R` or `E`, header length, body length, complete HTTP header and body. |

The launcher can send a longer prefix only after `M`. It keeps each
peer's bytes separate. A partial request holds no state in Alunan,
so another peer can submit a request between fragments. Rescanning
prefixes costs more work when a client sends one byte at a time.
The [HTTP limits](0730-issue-http.md) bound each scan. One exchange at
a time keeps replies paired with requests, but a slow adapter delays
every ready peer.

The launcher admits up to 32 peers. Each gets two seconds from
acceptance, even if it keeps sending bytes. A timeout or EOF during
a partial request closes the socket. When a client disconnects after
submission, the launcher still reads the reply so the next peer cannot
receive it. If the exchange takes longer than ten seconds, the launcher
stops accepting connections. It cannot safely match a late reply to
another request.

The response header includes its final blank line and fits in 256 bytes.
The body fits in [6,254 bytes](0720-issue-routes.md#render-the-committed-values).
Both tags end the exchange. A search for `Response.Edited` stops at
the pipe. Follow `E` in Python to see where `on_edit` receives the exact
JSON bytes before the socket write. A GET also returns 200, but carries
`R`. The transport never infers an event from the status or JSON.

## Lost replies

The tracker never repeats a submitted write. A failed event insert
rolls back the edit. Losing the adapter reply after commit leaves both
rows in SQLite. Both failures can produce `Uncertain`, HTTP 500 and no
callback. A broken pipe can also leave the caller without a reply.
Read the saved state before deciding what to do. A second POST can
create another issue.

[ADR 0734](0734-issue-live.md) adds an optional WebSocket listener
and a zero-length prefix for subscription checks in version 2.
The callback provides no replay. The [loopback checks](../../examples/issues/README.md#run-the-checks) compare
the reply and callback bytes with the saved event. They also reopen
the database after a lost reply.
