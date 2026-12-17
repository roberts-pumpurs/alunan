# 0155. Borrow a record in a scoped callback

Status: Accepted for the prototype

## Question

Can the relay reuse its receive buffer while the upstream socket
waits to send a text message? Who checked the text?

```sh
rg -n 'fn deliver|bind\(request|fn request|sendClient' examples/websocket-relay/src/main.alu
rg -n 'fn finish|textMessage|impl Message|impl Frame' examples/websocket/src/frames.alu
rg -n 'bound_input|lend_fields|callback_argument' src/adr_0036_compiler_architecture/lower*
```

[MessageState.finish](../../examples/websocket/src/frames.alu)
validates text after the final fragment. The [relay](../../examples/websocket-relay/src/main.alu)
used to split that message into an opcode and a byte view because
[bind](0088-bound-callbacks.md) accepted each separately. The upstream
sender could pair the text opcode with unrelated bytes.

```alunan
let result = handle withConnection(bind(request, message)) with Upstream(&stream);
```

Follow `request` to see the last use of the payload.
`withConnection` supplies the upstream socket. The bound argument
supplies the entire message. The receive buffer stays borrowed until
the call returns, including time spent waiting for the socket.

## Decision

Allow a shared record parameter in the bound prefix of a named
callback. Write `bind(read, &message)` for a local record. An existing
shared parameter can pass directly as `bind(read, message)`. Use the
ordinary [receiver checks](../../src/adr_0036_compiler_architecture/lower/records.rs)
for the record type and every field. The binding cannot take an
exclusive reference or capture a record that owns resources. Check
the field declarations. A shared parameter can omit the allocator
name even when the record contains a buffer.

Keep the loans of explicit arguments while checking bound inputs.
A helper that takes `&mut message` could write before calling
`read`. Reject that combination even when the callback appears first
in the argument list. The [loan analysis](../../src/adr_0060_loan_analysis.rs)
also treats the captured views as reads at the enclosing call. That
covers writes through another argument to the bytes behind a field.
A disjoint slice can still change.

The checker reserves the whole record even when the callback reads
only one field. Bind a field's byte view separately when the helper
needs to edit a sibling. The callback still needs an independent
result. Workers and concurrent connection handlers still require
unbound entry functions.

The interpreter and native adapter retain a reference to the record
for the call. Neither allocates a payload copy. The callback still
declares the effects it uses.

## WebSocket senders

Only the [frame module](../../examples/websocket/src/frames.alu) can
construct a `Message` or `Frame` directly. `Message.frame` borrows the
validated payload and preserves the opcode. A ping, pong or close can
produce a frame but cannot reach `Peer.deliver` as a message. The public
control constructors check the 125-byte limit. A close also checks the
status and the UTF-8 reason. `CloseCode.frame` uses known payload bytes.

Call `frame.sendServer(stream)` for an unmasked reply or
`frame.sendClient(stream)` for a masked request. Only the latter needs
Entropy. Callers still choose the correct method for the connection.
The frame certifies its contents. It carries no socket or session state.

## Evidence

Run `cargo test --locked --test packages scoped_callbacks_borrow_records`
and `cargo test --locked --test packages websocket_senders`. The
[callback fixture](../../tests/bind-record.alu) changes adjacent bytes,
calls a reader twice and reuses the storage after return. The
[frame fixture](../../tests/library/websocket-frames.alu) checks invalid
text, control lengths and close payloads. The negative cases try to
forge a continuation, overwrite a close and invalidate a live payload.

Run `sh examples/websocket/verify-all.sh` for exchanges through the
relay, including twelve concurrent 1 MiB replies on each address pair.
