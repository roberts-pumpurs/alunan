# Stream HTTP/1.1 responses

Add `http_codec = { path = "../http-codec" }` under `[dependencies]` in a
sibling package. The [library](src/lib.alu) uses core. The
[example client](tests/caller/src/main.alu) reads stdin and writes each
payload span to stdout. It reports status codes, the final Location
if present, the raw byte count and whether framing permits reuse on stderr.

## Feed a response

Keep the request method, a receive buffer and a scratch slice. The
example uses 4096 bytes for reads and 512 for scratch. Choose enough
scratch for one complete head, including the final empty line. Chunked
bodies reuse the slice for a single size or trailer line, excluding CRLF.
Keep the scratch bytes intact between calls. The decoder borrows each
input only for the call.

1. Start with `used = 0`. Call
   `readHead(method, &mut scratch, used, input, eof)` with `Method.Get`
   or `Method.Head`. Add `head.consumed` to both the input cursor and
   `used`. Pass only the unread suffix on the next call.
2. On `HeadState.More`, refill the receive buffer. On `Interim`, record
   the status, remember any `close` option, reset `used` to zero and
   continue with the same request. On `Final`, inspect `head.status`
   and the complete raw head in `scratch[0..used]`. Keep `head.close`
   for the reuse decision. It includes close-delimited framing.
3. If `head.locationEnd` is nonzero, check
   `head.locationStart <= head.locationEnd && head.locationEnd <= used`
   before slicing the head. The range excludes surrounding spaces and
   tabs. It preserves commas and percent escapes. Copy the value if
   needed after scratch reuse. Resolve it against the request URI and
   check destination grants before following any redirect.
4. Call `startBody(head.framing, head.length)`. For an existing body
   state, call `resetBody(&mut body, head.framing, head.length)`.
   Call `readBody(&mut body, &mut scratch, input, eof)` on the remaining
   bytes, even if the head ended at the buffer boundary. This lets a
   bodyless response complete without waiting for another read.
5. Check `step.start <= step.end`, `step.end <= step.consumed` and
   `step.consumed <= input.len()`. Deliver `input[step.start..step.end]`
   before refilling. Advance by `step.consumed`, which also counts chunk
   framing. Repeat on the unread suffix until `step.done`. An empty span
   can mean that the decoder consumed only metadata. When the input
   runs out, refill unless `eof` is set. At EOF, call again with empty
   input and `eof = true` if the last payload span left `done` false.
   This reports truncation after delivering the available bytes.
6. Reuse a connection only after `done`, if neither peer requested
   closure, framing was self-delimiting and the transport remains open.
   Associate leftover bytes only with an outstanding pipelined request.
   Discard unsolicited bytes after the last response and close the
   connection.

In fetch, replace the stdin read with
[`NetReceive.readBefore`](../../src/library/readExact.alu) on the granted
stream, or read authenticated plaintext from TLS. Set `eof` only for
clean end of input. A timeout, cancellation or transport error fails
the fetch. For `Framing.UntilClose`, an orderly close is the only end
marker. The decoder cannot detect a missing suffix in that case.

On `HeadError` or `BodyError`, discard the state and close the connection.
The consumer may already have seen part of the body. Wait for successful
completion before publishing a file or marking a cache entry complete.
Apply download limits and deadlines across all calls, including interim
responses and trailers.

## Verify the package

Set `A` to the absolute path of the Alunan compiler. Run from this directory.
The overflow boundary test expects a 64-bit native target.

```sh
"$A" fmt --check
"$A" check --locked
"$A" test --locked
"$A" lint --locked
"$A" build --locked
"$A" check --locked --target wasm32-wasip2
(
    cd tests/caller
    "$A" fmt --check
    "$A" check --locked
    "$A" lint --locked
    "$A" build --locked
)
python3 -B verify.py "$A"
```

[verify.py](verify.py) captures a response from Python's
`BaseHTTPRequestHandler` in memory. It compares decoded bytes, status
and reuse with `http.client.HTTPResponse` and checks raw counts against
the wire lengths. It checks strict errors and interim replies
against explicit expectations. Each case runs with one-byte and block
reads in the interpreter and native code. A separate native pipe check
holds back half a chunk until the caller emits the first half.
See [ADR 0500](../../docs/adr/0500-http-response-framing.md) for the
framing rules and limits.
