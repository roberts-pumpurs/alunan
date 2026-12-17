# 0734. Deliver committed edits to authorized WebSocket subscribers

## Question

A reader connects before two editors submit the same version. Can the
reader get both titles, a duplicate of the winner or an older event?

```sh
rg -n 'Response\.Edited|canSubscribe|authorize|issue\(' examples/issues/src examples/issue-live/src
rg -n 'on_edit|authorize_live|_exchange' examples/issues/transport.py
rg -n 'Authorization|authorize_live|publish|send\(' examples/issue-live/{live,verify_live}.py
rg -n 'MAX_PEERS|QUEUE_SIZE|PEER_SECONDS|pause_writing' examples/issue-live/live.py
rg -n 'UPDATE issues|INSERT INTO events' examples/issue-storage/adapter.py
```

Follow the [transaction](0710-issue-storage.md) through the
[handler](0731-issue-service.md). The version comparison allows one
update. The losing request returns HTTP 412. A failed event insert
rolls back the update. Only `Response.Edited` produces the private
`E` reply. The [launcher](../../examples/issues/transport.py) passes
the same body to `on_edit` and the HTTP connection. The callback runs
even if the editor disconnects after submitting the request.

## Subscription checks

Keep the [tracker's trust boundary](0733-issue-tracker.md). Its trusted
Python launcher owns a second loopback listener for `GET /events`.
The [Alunan upgrade function](../../examples/websocket/src/handshake.alu)
reads directly from a `TcpStream` and returns no authorization field.
Use the same Python WebSocket library as the [peer tests](../../examples/websocket/verify.py)
for the upgrade and framing. To trace a subscription, follow the Python
callback into the private pipe and then read the
[Alunan decision](../../examples/issue-live/src/lib.alu).

The launcher now sends `issues/2` and LF on the private pipe. The
[tracker](../../examples/issues/src/main.alu) rejects the old greeting
before issuing credentials. Nonzero lengths still carry HTTP prefixes.
A zero length introduces exactly 31 credential bytes. The tracker replies
with one byte, `A` for allow or `D` for deny. An HTTP peer cannot choose
the length prefix. The launcher computes it from a nonempty read.

One lock covers each complete exchange. If a handshake times out after
the launcher submits a check, the launcher still reads the decision
before releasing the lock. Otherwise the next request could receive
the previous subscriber's answer. A slow SQLite call can delay all
checks on this pipe.

The tracker checks the single `Authorization` field against the same
[`Sessions`](0732-issue-sessions.md) as HTTP. A reader or editor can
subscribe. A missing, repeated or invalid field gets HTTP 401 with a
Bearer challenge. The listener checks again before sending each message.
An idle socket can outlive the five-minute credential. A check cannot
recall bytes already sent. Restart discards both credentials.

## Delivery

The [listener](../../examples/issue-live/live.py) gives each subscriber
its own queue before sending HTTP 101. One sender takes messages in order
and sends each body once as a text message. No component re-encodes the
JSON or polls SQLite.
A search for `Response.Edited` alone misses the recipients. Follow
`on_edit=peers.publish` in the [caller](../../examples/issue-live/verify_live.py)
to see which listener receives the callback.

The listener admits 32 handlers, including incomplete handshakes. It
counts `handler_tasks` after `websockets` 17.4 registers a handler.
Recheck that ordering when changing the library version. Each handshake
and each authorization check gets two seconds.

The callback puts a reference to the body in each queue without waiting.
A peer can have one message in flight and 16 queued, each at most
[6,254 bytes](0720-issue-routes.md#render-the-committed-values). Socket
and library buffers take additional space. The listener aborts the
connection if the next message finds a full queue or the transport
keeps writes paused for two seconds. A burst can disconnect a reader
even if it would catch up later. Other readers keep their own positions.

Delivery covers an uninterrupted, authorized subscription. A new
subscriber starts with an empty queue. Disconnect and shutdown discard
pending messages. A [lost adapter reply](0733-issue-tracker.md#lost-replies)
can leave a committed event without a callback. Clients can fetch the
current issue after a gap. There is no replay or acknowledgement.
