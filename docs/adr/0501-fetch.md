# 0501. Stream HTTP bytes and validate issues before writing CSV

## Question

A server sends a complete JSON array in a chunk and closes before
the final zero chunk. Can a caller see the first issue on stdout?

```sh
rg -n 'issues-csv|readBody|\.done|openIssuesCsv|writeAll' examples/fetch/src
rg -n 'Phase\.(Size|Trailers|Done)|UnexpectedEof' examples/http-codec/src/body.alu
rg -n 'openIssuesCsv|nextIssue|issue.done|csvRow' examples/document-records/src/export.alu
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

Require an explicit DNS name and port in Host. Reject leading zeros
in the port so the launcher can use one spelling for both inputs.
The [named scope](0150-resolved-tcp.md) takes a visitor. The launcher
supplies the lookup name and the numeric grants. To check that Host
selects the intended site, a reviewer must also inspect the invocation.
The [example launcher](../../examples/fetch/README.md) passes the lookup
grant as the Host argument. Syntax checks alone cannot enforce that
equality. A caller that accepts untrusted host names needs a connection
API that checks the name and port against the grant before any write.

Send one request per connection. Accept 200 for a document and 204
for an empty GET or HEAD response. A partial response such as 206
cannot stand in for the requested document. Reject redirects without
using Location as another destination. Following even a relative redirect
would require resolving the target and checking its authority before
the next request. Reuse would require retaining unread response bytes
and tracking the next method. HTTPS would require a trust policy and
peer identity checks before sending any request bytes.
