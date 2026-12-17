# 0735. Count confirmed edits and live sends separately

## Question

Two subscribers each receive a message. Did the tracker save two edits?
Could either title or an authorization field appear in the log?

```sh
rg -n 'Response\.Edited|Response\.Fetched|ServiceError\.Stale' examples/issues/src
rg -n 'Config|HTTP_EVENTS|record\(|on_edit|ALUNAN_' examples/issues/transport.py
rg -n 'publish|record\(|peer.send' examples/issue-live/live.py
rg -n 'HTTP_EVENTS|Telemetry|record|edited|sent' examples/issues/telemetry.py examples/issue-live/verify_ops.py
```

Follow the [private reply](0733-issue-tracker.md#private-pipes) across
the process boundary. A fetch and an edit both return HTTP 200. Only
the edit carries the `E` tag. The [launcher](../../examples/issues/transport.py)
counts that reply once as `edited` before it calls `on_edit`. The
[listener](../../examples/issue-live/live.py) counts `sent` after each
WebSocket send completes. One edit can produce zero sends or one per
subscriber. A send gives no proof that a client read the message.

The [loopback test](../../examples/issue-live/verify_ops.py) checks one
saved event, one `edited` and two `sent` after both subscribers read the
same message. Follow `on_edit` for the body and `record` for the counts.
Searching only the Alunan source misses both callbacks.

## Keep the limits local

On a shared test machine a caller can limit how many incomplete requests
occupy HTTP connections and how long each holds a slot. The compiler
cannot infer that budget. Pass a frozen `Config` to `launch`. The HTTP
listener accepts 1 to 32 peers and gives each 1 or 2 seconds from
acceptance. Defaults remain 32 peers and 2 seconds.
The [live limits](0734-issue-live.md#delivery) stay fixed.

The launcher still owns both private pipes. The child receives the same
three tool grants. No setting selects a bind address, a credential,
a log file or a metrics endpoint.

## Keep only outcomes

Pass the same [recorder](../../examples/issues/telemetry.py) to both
listeners on one event loop. Each call supplies one name from a fixed
set. The recorder accepts no header, title, request, path, command
argument or exception detail. Omitting the recorder disables collection.

| Event | When to count it |
| --- | --- |
| `started`, `stopped` | The HTTP listener becomes ready or the launcher finishes cleanup. |
| `http_` and the [status code](../../examples/issues/README.md) | An `R` reply arrives. Partial requests produce no reply count. |
| `http_busy` | The HTTP listener refuses a connection at capacity. |
| `http_abandoned` | An admitted connection ends before the launcher reads a complete native reply. |
| `failed` | A private exchange or the edit callback raises an exception. |
| `edited` | The launcher reads a complete `E` reply, even if the callback fails. |
| `subscribed`, `denied` | The listener admits a subscriber or refuses authorization at upgrade or before a send. |
| `sent` | A send completes for one subscriber. |
| `slow` | The listener drops a subscriber after queue overflow or a write timeout. |

The log preserves order for the last 64 events. Counters survive
eviction. A fresh recorder starts empty. The log cannot identify which
issue, caller or subscription produced a count. Use the saved SQLite
events to check history. A [lost reply](0733-issue-tracker.md#lost-replies)
from the adapter can leave a committed edit without an `edited` count.
If the edit callback fails after the launcher reads `E`, the recorder
counts both `edited` and `failed`. The client gets no HTTP reply.
