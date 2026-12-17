# Edit issues on loopback

Run this example with synthetic data on a trusted machine. The listener
uses plain HTTP on `127.0.0.1`. The [SQLite adapter](../issue-storage/README.md)
requires `/usr/bin/python3` and SQLite 3.37 or newer. Anyone who can
inspect the adapter's arguments can read issue titles.

## Run the checks

Run these commands in `examples/issues` with Alunan on your path.

```sh
alunan fmt --check
alunan check --locked
alunan lint --locked
python3 -B verify.py "$(command -v alunan)"
```

The [verifier](verify.py) builds the native tracker, connects over TCP
and checks the saved rows and events after restart.

## Start a tracker from a trusted client

Use the [launcher](transport.py) to keep the child's standard input and
output private. The binary writes both credentials to its output pipe.
Keep both values out of logs, files, URLs and command arguments.

```sh
private=$(mktemp -d)
alunan build --locked -o "$private/tracker"
python3 -B - "$private" <<'PY'
import asyncio
import json
import sys
from pathlib import Path
from telemetry import Telemetry
from transport import Config, launch


async def create(root):
    log = Telemetry()
    limits = Config(max_peers=4, peer_seconds=1)
    async with launch(root / "tracker", root / "data",
                      config=limits, record=log.record) as service:
        reader, writer = await asyncio.open_connection(*service.address)
        writer.write(
            b"POST /issues HTTP/1.1\r\nHost: localhost\r\n"
            b"Authorization: " + service.editor + b"\r\n"
            b"Issue-Open: true\r\nContent-Type: text/plain\r\n"
            b"Content-Length: 4\r\n\r\nSave"
        )
        await writer.drain()
        response = await reader.read()
        assert response.startswith(b"HTTP/1.1 201 ")
        writer.close()
        await writer.wait_closed()
    print(json.dumps(log.snapshot()))


asyncio.run(create(Path(sys.argv[1])))
PY
```

The request returns HTTP 201 and `{"id":1,"version":1,"title":"Save","open":true}`.
The example prints only the [local telemetry](#limit-and-observe-a-launch).
Reuse the same private data directory to reopen `issues.sqlite3`.
Each launch issues a new reader and editor pair. Both expire after
five minutes. Send `service.reader` or `service.editor` as the complete
`Authorization` value on each [request](../issue-http/README.md#send-one-request).
Only the editor can create or edit an issue.

To authorize a live subscription, call `await service.authorize_live(field)`
inside the `launch` block. Pass the complete 31-byte `Authorization` value.
The tracker checks the same sessions it uses for HTTP. A current reader
or editor gets `True`. The [live listener](../issue-live/README.md)
checks again before each message. Only the trusted launcher can request
this check over the private pipe.

| HTTP status | Meaning |
| --- | --- |
| 200 | The server fetched or edited the issue. |
| 201 | The server created an issue. |
| 400 | Malformed request, repeated field or invalid route, including a PUT without a quoted version. |
| 401 | Missing, invalid or expired credential. |
| 403 | A reader attempted a write. |
| 404 | No issue has that ID. |
| 412 | The saved version differs from `If-Match`. |
| 500 | The write outcome is uncertain or the service could not encode a reply. |
| 503 | Storage is unavailable. Check the tool grants. |

After a lost reply or a 500, check saved state before submitting another
write. To observe successful edits, pass a synchronous `on_edit` callback
to `launch`. The callback receives the exact response body, including
`eventId`. Keep it short because it runs on the event loop.
[ADR 0733](../../docs/adr/0733-issue-tracker.md) explains when an event
can commit without reaching the callback.

## Limit and observe a launch

The example allows four HTTP connections and one second per connection.
`max_peers` accepts integers from 1 to 32. `peer_seconds` accepts 1 or 2.
Omit `config` for 32 peers and two seconds. Omit `record` to skip
collection. These settings leave the WebSocket limits unchanged.

For a successful create, expect `{"started": 1, "http_201": 1, "stopped": 1}`
in `counts`. The `recent` list keeps the last 64 events in order.
Counts cover every event since you created the recorder. Share it with
the [live listener](../issue-live/README.md#count-live-sends) to compare
edits with sends.
