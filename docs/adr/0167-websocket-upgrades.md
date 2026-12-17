# 0167. Check WebSocket addresses and protocol selection

Status: Accepted for the prototype

## Questions

Can `user@host` cause the named client to read stdin or resolve a name?
Will the client send a frame if the peer selects both WebSocket and h2c?

```sh
rg -n 'upgradeRequest|withConnection|stdin' examples/websocket/src/bin
rg -n 'fn upgradeRequest|fn record|fn offered|fn finish' examples/websocket/src/handshake.alu
rg -n 'validHttpHost|validOriginForm|validHttpTarget' src/library/uri.alu
```

Follow the [client](../../examples/websocket/src/bin) to see when it
constructs an [UpgradeRequest](0155-bound-records.md#websocket-upgrade-requests).
The constructor rejects the raw `@` before either operation.
Follow [UpgradeHeaders.record](../../examples/websocket/src/handshake.alu)
through the client branch to see why two selected protocols fail.
The client sends its first frame only after the upgrade succeeds.

## Decision

Keep syntax checks in [core::uri](../../src/library/uri.alu). They
borrow bytes and need no allocator, resolver or socket. The client
keeps the original bytes in private fields. The launch grant selects
the destination independently of the HTTP Host field.

* `validHttpHost` accepts a nonempty registered name, including dotted
  IPv4 text, or a bracketed IPv6 or IPvFuture literal. Follow
  [RFC 3986 section 3.2.2](https://www.rfc-editor.org/rfc/rfc3986.html#section-3.2.2)
  for the host grammar. Our profile excludes raw commas and requires
  a decimal port in 0 through 65535 when a colon introduces a port.
  A registered name can pass even if DNS has no entry for it.
* `validOriginForm` requires a leading slash and permits a query.
  Both clients send this form. Percent escapes need two hex digits.
  Validation leaves the bytes encoded. A raw fragment marker fails.
* `validHttpTarget` also accepts an absolute HTTP or HTTPS URI with
  a valid authority, as described in
  [RFC 6455 section 4.2.1](https://www.rfc-editor.org/rfc/rfc6455.html#section-4.2.1)
  and [RFC 9112 section 3.2](https://www.rfc-editor.org/rfc/rfc9112.html#section-3.2).
  The echo server checks the Host field separately. It does no virtual
  host routing. An HTTPS request target cannot enable TLS on this socket.

The server accepts a list of offered protocols that includes WebSocket.
Each item can have a version after a slash. Both peers require
`Upgrade` among the Connection tokens. Check the entire list and
repeated fields even after a match. Ignore empty list members.
A malformed later item invalidates the upgrade.

The client offered only WebSocket. Require a single Upgrade field
whose trimmed value equals `websocket` ignoring ASCII case. See
[RFC 6455 section 4.1](https://www.rfc-editor.org/rfc/rfc6455.html#section-4.1).
Reject Content-Length on a 101 response, including zero, under
[RFC 9110 section 8.6](https://www.rfc-editor.org/rfc/rfc9110.html#section-8.6).

The validators return a Boolean. Callers can distinguish Host and
path errors, but finding the offending byte takes a second look at
the input. [Core cases](../../tests/programs/http-uri.alu) exercise
the grammar. [Peer tests](../../examples/websocket/verify.py) check
the accept queue, rejection before the first frame and a successful
echo after a request with several offers.
