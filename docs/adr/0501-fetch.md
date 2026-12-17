# 0501. Stream HTTP bytes and validate issues before writing CSV

## Question

A server sends a complete JSON array in a chunk and closes before
the final zero chunk. Can a caller see the first issue on stdout?

```sh
rg -n 'issues-csv|readBody|\.done|openIssuesCsv|writeAll' examples/fetch/src
rg -n 'Phase\.(Size|Trailers|Done)|UnexpectedEof' examples/http-codec/src/body.alu
rg -n 'openIssuesCsv|nextIssue|Step.End|csvRow' examples/document-records/src/export.alu
```

GET can write the entire array before it reports the error.
`issues-csv` writes nothing. Follow the [body decoder](../../examples/http-codec/src/body.alu)
past the last payload byte. It still expects a size line and the end
of the trailers. In [receive](../../examples/fetch/src/main.alu),
`step.done` guards the call to `publishIssues`. That call passes the
body to [openIssuesCsv](../../examples/document-records/src/export.alu).
That function writes the header before it checks the first record.
The caller keeps the CSV private until the exporter returns success.

## Decision

Use one [response decoder](0500-http-response-framing.md) for both
output policies. Each step reports the number of wire bytes consumed
and a range of payload bytes. GET writes the range before the next
socket read. Both modes use [writeAllWhenReady](0171-task-output.md)
so a full nonblocking pipe pauses the client until the consumer drains
it or the host cancels the wait. Retaining the whole response would
let GET suppress output on a late framing error, but memory would grow
with the download.

For issue export, bound both the input and the output. This costs a
second buffer and limits the document size. It also lets a late error in
a closed issue suppress all earlier open rows. A successful export
validates the bytes before the first stdout write. It cannot undo a
partial write if the consumer closes the pipe.

## Which name controls the connection?

```sh
rg -n 'Host:|withResolvedConnection|sendAllBefore' examples/fetch/src
rg -n 'ALUNAN_RESOLVE|ALUNAN_CONNECT' src/adr_0071_host_environments/launch.c
rg -n 'resolver_grants|matches_grant|with_resolved_connection|visit\(' src/adr_0071_host_environments/network.c
```

Follow `authority` in [main](../../examples/fetch/src/main.alu).
The [request](../../examples/fetch/src/lib.alu) borrows those bytes for
Host. [`withResolvedConnectionTo`](0502-tcp-authority.md) checks the
same bytes against the granted name and port before DNS lookup.
The launcher still grants numeric destinations independently.
The [peer test](../../examples/fetch/verify.py) leaves both listeners
idle when the argument changes only the port, the name or its case.
The original visitor-only API let the client send a different Host to a
permitted address. Other callers must also use the checked name when
they write their request.

Send one request per connection. Accept 200 for a document and 204
for an empty GET or HEAD response. A partial response such as 206
cannot stand in for the requested document. A direct fetch rejects redirects.
[`--follow`](0503-fetch-redirects.md) resolves Location and checks
the original authority before each new connection. The separate
[batch command](0505-batch.md) keeps unread bytes for the next response.
[Uploads](0504-streaming-put.md) accept only a final 204 and never retry.
HTTPS still needs explicit trust and peer identity checks before any
application bytes leave the client.

## Slow consumer

On arm64 macOS, a loopback server sent a fixed-length GET response
while the reader left stdout untouched for 500 ms. The server was still
waiting to finish its write when the reader resumed. The reader then
compared every byte with the original repeating sequence from 0 to 255.

Running `/usr/bin/time -l` on the client reported peak resident memory
of 2,208 KiB for 4 MiB and 2,192 KiB for 32 MiB. These two runs include
the process and resolver. They do not establish an upper bound.
The [package test](../../examples/fetch/verify.py) separately checks
that cancellation stops a writer blocked on stdout.
