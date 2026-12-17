# 0504. Stream one HTTP PUT from stdin

## Question

A producer writes a prefix and leaves the pipe open. Can the server
receive the prefix now? If the user cancels the read, does the client
mark the upload complete?

```sh
rg -n 'Stdin|chunked|sendAllBefore|PUT |readHead' examples/fetch/src
rg -n 'sendAllWith|StreamOutput.write|WriteZero' src/library/sendAll.alu
```

## Decision

The server can receive the prefix. In [send](../../examples/fetch/src/bin/upload.alu),
each nonempty read becomes a chunk. The 4,104-byte buffer holds up
to four hexadecimal digits, CRLF, 4,096 payload bytes and another
CRLF. The client writes the count backwards from the first CRLF.
It sends `0\r\n\r\n` only when a read succeeds with zero bytes.
Cancellation during the read leaves the request incomplete.

Give [upload](../../examples/fetch/src/bin/upload.alu) its own entry
point so the download commands keep their existing grants. The length
of a pipe's contents is unknown. A Content-Length header would require
a count from the caller or a complete copy of the input. Servers that
require Content-Length cannot use this command.

The client checks each write before reading more input. Follow
[sendAllBefore](../../src/library/sendAll.alu) through its handler to
`sendAllWith`. After a short write the loop offers only the remaining
bytes. A zero write or an error stops the loop. A failed transfer can
leave a prefix on the wire. The client cannot retract those bytes.

## Which destination receives the body?

```sh
rg -n 'withResolvedConnectionTo|uploadRequest|validateTarget|Host:' examples/fetch/src
rg -n 'Resolve.matches|WithResolvedConnection' src/adr_0071_host_environments/connect.alu
rg -n 'Resolve_matches|matches_grant|visit\(' src/adr_0071_host_environments/network.c
```

Follow `authority` through [uploadRequest](../../examples/fetch/src/lib.alu)
and the connection callback. The constructor checks the same host and
path rules as `request`. The same authority bytes must pass the
[name and port check](0502-tcp-authority.md) and appear in Host.
The provider can try several granted addresses during setup. Once
the callback starts, the provider never replays it. The client sends
one request, ignores Location and closes the connection. Plain HTTP
does not authenticate the peer.

## What counts as success?

```sh
rg -n 'readHead|Interim|204|Method.Head' examples/fetch/src/bin/upload.alu examples/http-codec/src/head.alu
```

The client reads replies after it finishes sending. A server that
rejects the request early can stop reading and cause a write timeout
before the client sees the status.

The [decoder](0500-http-response-framing.md) uses `Method.Get` for
ordinary response framing. Only HEAD needs a method-specific exception.
After each interim response, `receive` resets the scratch length and
passes any unread bytes to `readHead` again. The PUT succeeds only
after a valid final 204 and a successful close. A lost reply leaves
the result unknown.

## Slow peer

On arm64 macOS, a loopback peer paused for 500 ms after the request
head. The client read a file through stdin. In all ten runs the file
offset was unchanged between 250 ms and 500 ms and still below EOF.
The peer resumed, checked every byte against the repeating sequence
0 through 255 and returned 204.

Five alternating runs per size gave the same median peak resident
memory of 2,192 KiB with `/usr/bin/time -l`. The range was 2,176 to
2,192 KiB for 4 MiB and 2,160 to 2,192 KiB for 32 MiB. These process
measurements include the resolver. They do not establish an upper bound.
