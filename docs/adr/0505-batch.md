# 0505. Pipeline a bounded batch on one checked connection

## Question

Run `batch GET localhost:8080 /a /b`. One read ends the chunked
response for `/a` and contains the start of the response for `/b`.
Which bytes can the client pass to the next head parser?

```sh
rg -n 'readHead|readBody|consumed|\.done|\.close' examples/fetch/src/bin/batch.alu
rg -n 'Phase\.(Trailers|Done)|consumed:' examples/http-codec/src/body.alu
rg -n 'step.close|HeadState.Interim|Framing.Empty' examples/http-codec/src/head.alu
```

Follow the [body decoder](../../examples/http-codec/src/body.alu)
past the zero chunk. The empty line after the trailers completes
the first response. The [client](../../examples/fetch/src/bin/batch.alu)
returns `at + step.consumed` from `Responses.consume`. That count
includes the head bytes consumed in this call and any chunk metadata.
Only the payload range goes to stdout. Follow `at += consumed` in
`receive` to the next call on `&buffer[at..n]`. That suffix starts
with the next head once `step.done` decrements `remaining`.

An interim head leaves the same request outstanding. HEAD and 204
can complete with zero body bytes. The client must check completion
even when the head ends at the last byte of a read. Otherwise it can
wait for input the server has no reason to send.

## Decision

Use one method for the whole queue. The client can interpret each
reply with the same [framing rules](0500-http-response-framing.md)
and count completed replies in order. A mixed queue would require
looking up the method at each response boundary. Limit the batch to
eight requests of at most 1,024 path bytes each. This bounds the
path data sent before the first read to 8,192 bytes.

```sh
rg -n 'request\(|withResolvedConnectionTo|bind\(|\.send' examples/fetch/src/bin/batch.alu
rg -n 'fn send|Host:|Connection: close' examples/fetch/src/lib.alu
```

The queue borrows the command arguments. `main` validates every path
before it passes `argv[2]` to the [checked connection](0502-tcp-authority.md).
`connected` builds each request again from those immutable arguments.
This repeats validation but avoids a second collection of borrowed
requests. Follow `argv[2]` through `request` to the Host field in the
[request writer](../../examples/fetch/src/lib.alu).

Only the last request asks the peer to close. A search for the header
alone cannot tell which requests include it. Follow the choice between
`sendPersistent` and `send` to the final bytes passed to `sendWithEnding`.

Pipelining lets the peer receive the second request before it answers
the first. The client cannot withdraw later requests if the first
reply fails. It never reconnects to replay them. If an interim or
final head says `Connection: close` while more replies are due, the
client fails before writing that response's body. A body delimited
by EOF has the same restriction. After the last response the client
discards any extra bytes and closes the stream.

The [peer test](../../examples/fetch/verify_batch.py) checks all
request bytes on one accepted socket before sending adjacent replies.
TCP can split a single write across reads. Follow the input cursor
above to check how the client handles a shared read. See the
[batch commands](../../examples/fetch/BATCH.md) to reproduce the test.
