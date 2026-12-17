# 0131. Return a record that borrows its input through Result

Status: Accepted for the prototype

## Question

When can the WebSocket server reuse the bytes of a fragmented text
message? Can the echo handler receive a close frame as a message?

```sh
rg -n 'struct Message |fn finish|state.finish|onMessage|Peer.deliver' examples/websocket/src/frames.alu
rg -n 'fn deliver|message.data' examples/websocket/src/bin
```

[MessageState.finish](../../examples/websocket/src/frames.alu) checks
the [remaining text](0161-utf8-prefix.md) after the last fragment.
It constructs a Message only for a complete
text or binary message. The fields are private. A handler receives
`&Message` and reads the opcode and data from the same value.

The [echo handler](../../examples/websocket/src/bin/server.alu) lends the
payload to the sender. The [client](../../examples/websocket/src/bin/command/mod.alu)
writes it to stdout. The buffer must stay borrowed even if the sender
suspends. The next frame can overwrite those bytes after the last use.
To find that use, follow the handler installed around `receive`. The
signature of `finish` identifies the source of the bytes. It cannot
tell you which handler runs.

## Decision

Extend [record results](0117-signed-record-results.md) to records that
store borrowed views and own no resources. Use the existing
[return source](0024-permission-aliases.md) after the whole Result.

```alunan
fn finish(&mut self, data: Bytes) -> Result<Message, IncomingError> from data
```

The `from data` clause lets the caller use the state again while
the message still borrows the input. Returning a view of local
storage or another parameter fails the check. The caller must keep
the source valid while a later use can still read it through the
Result, the record or a field.

The [loan checker](../../src/adr_0060_loan_analysis.rs) follows the
borrow through `Ok`, calls and matches. On the success edge of `?`
it transfers the loans to the extracted value. On the failure edge
the error carries none of the success value's loans. A call returning
several views keeps all its declared sources live together. Extracting
one field can therefore keep another field's source borrowed too.

The [type check](../../src/adr_0059_compiler_data.rs) keeps the rules
for cleanup owners and implicit control exits unchanged. A record
that both owns a buffer or file and borrows bytes still cannot travel
through Result. The native representation already stores a record in
the success slot. A Bytes field holds the existing view. Returning
the record requires no payload allocation or runtime lifetime tag.

## Checks

Run `cargo test --locked --test packages borrowed_record_results`.
The [fixture](../../tests/borrowed-message.alu) writes beside a live
view and reuses the borrowed range after its last read. It also
propagates an empty input error. The [negative cases](../../tests/packages.rs)
try to overwrite a live range, return a local view and borrow an
undeclared input. The [WASI test](../../tests/wasi.py) runs the same
fixture on both 32-bit profiles without imports.

Run `sh examples/websocket/verify-all.sh` to exercise the two handlers,
including a ping between fragments, interleaved 1 MiB messages and
a blocked writer during shutdown.
