# Fetch a document over HTTP/1.1

Run these commands in `examples/fetch` on macOS or Linux with Alunan
on your path. In one terminal, serve a sample issue list on loopback
with Python's `http.server`. Use a version that supports `--protocol`.

```sh
mkdir -p target/site
printf '%s\n' '[{"id":7,"title":"Fix a, b","open":true},{"id":8,"title":"Done","open":false}]' > target/site/issues.json
python3 -m http.server 8080 --bind 127.0.0.1 --protocol HTTP/1.1 --directory target/site
```

In a second terminal, build the command and run all three modes.

```sh
mkdir -p target
alunan build --locked --bin fetch -o target/fetch
(
    export ALUNAN_RESOLVE=localhost:8080
    export ALUNAN_CONNECT=127.0.0.1:8080
    target/fetch HEAD "$ALUNAN_RESOLVE" /issues.json
    target/fetch GET "$ALUNAN_RESOLVE" /issues.json
    target/fetch issues-csv "$ALUNAN_RESOLVE" /issues.json
)
```

HEAD writes nothing. GET prints the original JSON. The last command
sends GET and writes two CSV lines with CRLF endings.

```csv
id,title
7,"Fix a, b"
```

To fetch two to eight paths from the same server, use
[`batch`](BATCH.md). To send a PUT, see [Upload bytes from stdin](#upload-bytes-from-stdin).

## Choose the destination

```text
fetch [--follow] GET HOST PATH
fetch [--follow] HEAD HOST PATH
fetch [--follow] issues-csv HOST PATH
```

Set `ALUNAN_RESOLVE` to one DNS name and port and pass the same value
as `HOST`. The client uses those argument bytes for the HTTP Host field
and [checks the name and port](../../docs/adr/0502-tcp-authority.md)
before lookup. Even a change from `localhost` to `LOCALHOST` fails.

Set `ALUNAN_CONNECT` separately to the numeric endpoints you allow.
The [TCP provider](../../docs/adr/0150-resolved-tcp.md) still requires
a resolver answer that matches a granted address and port.

Supply `HOST` as an ASCII DNS name, a colon, and an unpadded decimal
port between 1 and 65535. For example, use `localhost:80`. Both
`localhost` and `localhost:080` fail. Each label contains 1 to 63
letters, digits, or internal hyphens. The final label starts with a
letter. The name can contain up to 253 bytes including dots.

For `PATH`, pass an ASCII path starting with a single slash. Include
the query if needed, as in `'/issues?q=a%20b'`. Use two hex digits
after each percent sign. The command rejects fragments, spaces,
backslashes, control characters, and full URLs before connecting.

Use this command only for plain HTTP. It sends Host and
`Connection: close` and accepts no custom headers or upload body.
Do not put secrets in the path or query. The command rejects HTTPS.

## Follow redirects on the same origin

By default, every redirect fails. Put `--follow` before the command to
allow up to five redirects with status 301, 302, 303, 307, or 308.
With the sample server still running, request a directory without
its trailing slash. The server redirects to `/docs/`. The client
prints `Hello` after the second request.

```sh
mkdir -p target/site/docs
printf '%s\n' 'Hello' > target/site/docs/index.html
ALUNAN_RESOLVE=localhost:8080 ALUNAN_CONNECT=127.0.0.1:8080 \
    target/fetch --follow GET localhost:8080 /docs
```

For `localhost:8080` and the path `/docs/start`, the following Location
values all request `/docs/end?q=1`.

- `/docs/end?q=1`
- `end?q=1`
- `http://localhost:8080/docs/end?q=1`

Each request keeps its method and the exact original Host field.
The [redirect policy](../../docs/adr/0503-fetch-redirects.md) rejects
changes to the name, case, or port even if both names resolve to the
same address. It also rejects credentials, `//host/path`, dot segments,
fragments, query-only references, and repeated paths with the same query.

The client closes each connection after the redirect head. It skips
the redirect body and starts fresh deadlines for the next request.
Only the last response can write to stdout.

## Interpret the result

Check the exit status before using the output. Zero means success.
A failed GET can leave a body prefix on stdout.

| Mode | Accepted final status | Output |
| --- | --- | --- |
| GET | 200 or 204 | Body bytes as they arrive. A 204 has no body. |
| HEAD | 200 or 204 | No output, even with a nonzero Content-Length. |
| issues-csv | 200 | CSV for open issues after the entire response passes validation. |

The [decoder](../http-codec/README.md) skips interim replies and rejects
101. It removes chunk framing and leaves content encodings intact.
An early EOF fails a fixed-length or chunked response. For a body
delimited by connection close, an orderly EOF is the only end marker.
The client cannot detect a missing suffix in that case.

`issues-csv` accepts the [issue array format](../document-records/README.md#accepted-json).
It allows 16,384 body bytes, 1,024 decoded UTF-8 bytes per title, and
16,384 CSV bytes including the header. Invalid framing, an invalid
record, or a size limit violation leaves stdout empty.
Once writing starts, a failed output stream can still leave partial CSV.

## Memory and time limits

GET and HEAD use a 4,096-byte receive buffer and 16,384 bytes of
scratch space. Each response head must fit in scratch, including the
final blank line. The decoder reuses scratch for one chunk size line
or trailer line at a time, excluding CRLF. GET has no total body size
limit. The [native TCP provider](../../src/adr_0071_host_environments/network.c)
also keeps a 16,384-byte receive buffer per stream. These sizes exclude
the system resolver, socket buffers, and other process memory.

`--follow` reserves 16,384 bytes for Location and 81,925 bytes for
the resolved paths and queries, including one separator per redirect.
If the next target would overflow that history, the command fails
before another lookup.

The host can block during name lookup. Each pending connection gets
up to five seconds after lookup. The client sets one five-second
deadline for all request writes. The TCP provider also limits each send
to three seconds. A separate five-second deadline covers all response
reads. Interim replies and partial chunks do not restart it.

A slow stdout reader stops further socket reads. The read deadline
continues to run, but it cannot interrupt a stdout write. The next
socket read can time out even if data has arrived. Use SIGINT or
SIGTERM to cancel a network or pipe wait. Cancellation during lookup
waits for the system resolver to return. Check the exit status even
when stderr is empty. The host can cancel diagnostic writes too.

## Verify the package

Set `A` to the absolute path of the Alunan compiler.

```sh
"$A" fmt --check
"$A" check --locked --bin fetch
"$A" build --locked --bin fetch
"$A" test --locked
"$A" lint --locked --bin fetch
python3 -B verify.py "$A"
```

The [native tests](verify.py) check each request in a redirect chain.
They grant two loopback ports and require both listeners to stay idle
after a rejected Location. The slow consumer test pauses stdout until
the peer can no longer send, then checks every byte after the reader
resumes. When `ps` is available, the test reports resident memory before
the response and at the stall. Neither sample measures peak memory.
See [ADR 0501](../../docs/adr/0501-fetch.md) for the publication and
authority decisions.

## Upload bytes from stdin

Use `upload HOST:PORT PATH` with a plain HTTP/1.1 endpoint that accepts
chunked PUT requests and returns `204 No Content`. Python's
`http.server` above does not implement PUT. To run the upload against
a local test peer, run this command in `examples/fetch`.

```sh
python3 -B verify_upload.py "$A"
```

The [verifier](verify_upload.py) starts its own loopback listeners.
It also uses `cc` to build a copy of the command with a
[test header](tests/upload-io.h) that limits each send to two bytes
and can report a failed socket close.

For your own server, set both [destination grants](#choose-the-destination).
This example writes three bytes to `/sample` on port 8081.

```sh
mkdir -p target
alunan build --locked --bin upload -o target/upload
printf '\000\377A' | ALUNAN_RESOLVE=localhost:8081 ALUNAN_CONNECT=127.0.0.1:8081 \
    target/upload localhost:8081 /sample
```

The command sends bytes as they arrive. Close stdin to finish the
request. Success is silent. Check the exit status before you assume the
server accepted the upload. A failure can leave part or all of the
body at the server. The command never retries or follows a redirect.

One five-second deadline covers the request head, all chunks and
the terminator. It cannot interrupt a blocked stdin read. If stdin
resumes after the deadline, the next write fails. Use SIGINT or
SIGTERM to cancel the wait. A separate five-second deadline covers
all response heads, including interim replies. Each head must fit
in 16,384 bytes.

See [ADR 0504](../../docs/adr/0504-streaming-put.md) for the framing
and failure rules.
