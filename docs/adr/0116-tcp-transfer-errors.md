# 0116. Report the confirmed byte count on a failed TCP transfer

Status: Accepted for the prototype

## Question

If the peer closes during an eight-byte length, does the server send a
protocol error? Can it read the whole length from the buffer?

```sh
rg -n 'fn readLength|readExactWith|ReceiveFailure' examples/websocket/src/frames.alu
rg -n 'UnexpectedEof|WriteZero|move e' src/library/{readExact,sendAll}.alu
```

Follow the question mark on [readExactWith](../../src/library/readExact.alu)
back to the match in [receive](../../examples/websocket/src/frames.alu).
An incomplete length ends the exchange. A complete but malformed
length triggers close code 1002. Searching for the close code misses
the early return on a failed transfer.

## Decision

Both helpers borrow the [stream](0083-scoped-streams.md). Each call
starts its count at zero. Advance by the count the provider confirms
and request only the remaining suffix. An empty slice succeeds without
a request.

| Result | What the caller knows |
| --- | --- |
| ReceiveFailure.UnexpectedEof(n) | The peer ended input after n bytes. |
| ReceiveFailure.Read(n, cause) | The first n bytes are available. The next read failed. |
| SendFailure.WriteZero(n) | A nonempty write returned zero after n bytes. |
| SendFailure.Write(n, cause) | The provider accepted n bytes before the failed write. |

[sendAll](../../src/library/sendAll.alu) cannot tell whether the peer
consumed the bytes. A count covers one helper call. It excludes earlier
calls for the header, mask or previous chunks. The echo application
ends the exchange on failure. It never replays a frame.

Run `cargo test --locked tcp_failures`. The [test provider](../../tests/library/transfer-errors.c)
supplies three bytes and EOF. It accepts two bytes of a five-byte
write and checks that the next request contains the last three bytes.
The [Alunan caller](../../tests/library/transfer-errors.alu) checks
the counts, the broken pipe and a separate zero-byte write.

Can the next deadline fail after a short transfer? Run
`cargo test --locked tcp_clock_failure`. The [clock fixture](../../tests/library/tcp-deadlines.c)
denies the next clock read after readiness, a three-byte read and a
two-byte write. The [caller](../../tests/library/tcp-deadlines.alu)
checks each cause and both counts. The fixture also advances time
by three seconds during a poll and an interrupted send. A second
send on either path fails the test.
