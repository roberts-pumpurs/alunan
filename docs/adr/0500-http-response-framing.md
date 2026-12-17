# 0500. Stop at the end of one HTTP/1.1 response

## Question

A read contains the end of a HEAD response with `Content-Length: 777`
and a chunked GET response. Does the client skip 777 bytes? Where does
the payload end if the last chunk carries trailers?

```sh
rg -n 'HEAD|CHUNKS|pipeline' examples/http-codec/verify.py
rg -n 'fn (readHead|readBody)|Framing\.|HeadState\.' examples/http-codec/src
rg -n 'locationStart|step.consumed|request \+=' examples/http-codec/tests/caller/src
```

Follow the [head parser](../../examples/http-codec/src/head.alu) to see
why HEAD selects empty framing. The [body decoder](../../examples/http-codec/src/body.alu)
consumes zero bytes for that response. The
[caller](../../examples/http-codec/tests/caller/src/main.alu) advances to
GET at the same input offset. Follow the zero chunk through the final
empty trailer line. The caller advances by the wire count and emits only
the returned payload range.

## Decision

Keep socket reads and request ordering in the caller. The
[WebSocket handshake](0172-delimited-reads.md) relies on the TCP provider
to keep the suffix after a line. A TLS reader or a captured response
can supply several messages in one plaintext buffer.
The codec accepts any split and returns one head or at most one contiguous
payload range per call. Callers must drain the suffix before refilling.
They can stop reading while the consumer is busy. The library stores no
payload and requires no allocator or network grant.

Keep the raw head in caller storage. That costs one copy of each head
byte and lets the client inspect fields without a second receive buffer.
A Location range refers to those bytes until scratch reuse. A comma can
be URI data. Reject repeated Location fields and keep commas intact. See
[RFC 9110 section 10.2.2](https://www.rfc-editor.org/rfc/rfc9110.html#section-10.2.2).
The codec neither resolves a URI nor grants a destination.

## Framing rules

Apply [RFC 9112 section 6.3](https://www.rfc-editor.org/rfc/rfc9112.html#section-6.3)
to GET and HEAD. Informational responses precede the final response.
Reject 101 because the client has no protocol switch. HEAD, 204 and
304 end at the empty line. Reject either framing field on 1xx and 204.
Accept repeated decimal lengths only when all values agree. Reject a
message with both Transfer-Encoding and Content-Length. Accept only the chunked
transfer coding. Otherwise a declared length counts payload octets.
Without either field, read to EOF and retire the connection.

Follow [section 7.1](https://www.rfc-editor.org/rfc/rfc9112.html#section-7.1)
for hexadecimal chunk lengths, extensions and trailers. Discard extensions
and trailers after checking their syntax. Reject Content-Length and
Transfer-Encoding in trailers. Content encodings remain intact.
Reject lengths that exceed `usize` before arithmetic can wrap.
[HTTP sets no universal field limit](https://www.rfc-editor.org/rfc/rfc9110.html#section-5.4).
The scratch size limits a whole head or one chunk metadata line.
Exceeding either limit fails the response. The library places no limit
on the total number of chunks or interim replies.

The compiler checks slice bounds. It cannot establish that the caller
retained the same scratch bytes or supplied the right request method.
Follow the cursor and outstanding requests in the caller to check those
facts. A framing error ends the exchange. A successful response permits
[connection reuse](https://www.rfc-editor.org/rfc/rfc9112.html#section-9.3)
only after the whole body and any trailers arrive.

The [acceptance commands](../../examples/http-codec/README.md#verify-the-package)
check captured bytes and a pipe. They leave DNS, TCP cancellation, TLS
identity and redirect authorization to the fetch client.
