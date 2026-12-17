# Subscribe to local issue edits

Use synthetic data on a trusted machine. The [tracker](../issues/README.md)
and the WebSocket listener use separate ports on `127.0.0.1`. Both send
plain traffic. The trusted launcher sees both credentials. Keep them out
of logs, files, URLs and command arguments. The SQLite adapter receives
issue titles as command arguments.

## Run the checks

Run these commands in `examples/issue-live` with Alunan and uv on your path.
The scripts use Python 3.11 or newer and `websockets==17.4`.

```sh
alunan fmt --check
alunan check --locked
alunan lint --locked
uv run verify_peers.py
uv run verify_live.py "$(command -v alunan)"
uv run verify_ops.py "$(command -v alunan)"
```

The [peer checks](verify_peers.py) exercise the listener with a paused
reader. The [tracker check](verify_live.py) builds the native tracker,
races two HTTP edits and compares WebSocket messages with the HTTP bodies
and saved events. It reopens the database and tries both old credentials.

## Attach a listener

Start the [tracker](../issues/transport.py) with a fresh
[`Subscribers`](live.py) instance. Use the same event loop for both
listeners. The [working caller](verify_live.py) imports `launch` from
`../issues/transport.py` and `Subscribers` from `live.py`. This example
uses its HTTP and WebSocket helpers with an empty data directory.

```python
peers = Subscribers()
async with (
    launch(binary, directory, on_edit=peers.publish) as service,
    peers.listen(service.authorize_live) as (host, port),
):
    url = f"ws://{host}:{port}/events"
    async with subscribe(url, service.reader) as peer:
        await send(service, request(b"POST /issues", service.editor, "first"))
        status, body = await send(service, edit(service.editor, "updated"))
        assert status == 200
        text = await peer.recv()
        assert text.encode("utf-8") == body
```

Use [`subscribe`](verify_live.py) with the reader or editor credential.
It sends one `Authorization` header during the upgrade, disables proxy
use and turns off client logging. Only the editor can change issues.
Wait for the upgrade to succeed before submitting the edit.

Each message contains the JSON text of one successful edit, including
`eventId`. Creation and reads produce no messages. An expired session
cannot receive new edits. If the socket closes, fetch the current issue
over HTTP. A new subscription starts empty, even after a restart.
[ADR 0734](../../docs/adr/0734-issue-live.md) explains the delivery limits.

## Count live sends

Use one [recorder](../issues/telemetry.py) for the launcher and the
listener. In the example above, import `Telemetry` from `telemetry`
alongside the import from `transport`. Create `log = Telemetry()`.
Pass `record=log.record` to both `Subscribers` and `launch`. Keep
`on_edit=peers.publish` to deliver the bodies.

Read `log.snapshot()` after the listeners close. Expect one `edited`
and one `sent` for the example. The [two-subscriber check](verify_ops.py)
compares both messages with one saved edit. [ADR 0735](../../docs/adr/0735-issue-telemetry.md)
explains which outcomes the counters can distinguish.
