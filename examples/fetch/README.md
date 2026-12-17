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

## Choose the destination

```text
fetch GET HOST PATH
fetch HEAD HOST PATH
fetch issues-csv HOST PATH
```

Use a trusted launcher. Set `ALUNAN_RESOLVE` to one DNS name and port.
Pass that same value as `HOST`. Set `ALUNAN_CONNECT` separately to the
numeric endpoints you allow. The [TCP provider](../../docs/adr/0150-resolved-tcp.md)
requires a resolver answer that matches a granted address and port.

`HOST` supplies only the HTTP Host field. The command checks its syntax.
The current connection API cannot compare it with the lookup grant.
A different valid name could select another site on the same server.
Keep both the arguments and the grants under the launcher's control.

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
Do not put secrets in the path or query. The command rejects HTTPS
URLs and every redirect, even one back to the same host.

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
"$A" check --locked
"$A" build --locked
"$A" test --locked
"$A" lint --locked
python3 -B verify.py "$A"
```

The [native tests](verify.py) use local listeners and the system
resolver for `localhost`. The slow consumer test pauses stdout until
the peer can no longer send, then checks every byte after the reader
resumes. When `ps` is available, the test reports resident memory before
the response and at the stall. Neither sample measures peak memory.
See [ADR 0501](../../docs/adr/0501-fetch.md) for the publication and
authority decisions.
