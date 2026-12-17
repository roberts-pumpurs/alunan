# 0198. Check the caller's bytes after a read handler replies

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).

## Question

If a handler reports one byte read, how can a reviewer tell whether
it changed a second byte? What survives a cancelled read?

```sh
rg -n 'Input.read|into\[|Cancelled' verification/reads.alu
target/debug/alunan dump-lean --machine --item installed verification/reads.alu
rg -n 'observed|parents|restored' verification/ReadChecks.lean
```

Follow each request to the installed method. Compare the argument to
the caller's buffer in the state immediately after the matching reply.

## Decision

An installed method without captures or nested providers can borrow
a [mutable range](0197-mutable-ranges.md) on the same terms as an
internal helper. Restore the caller's bytes on success and failure.
Keep read and write errors distinct, including variants such as
`Cancelled` that have the same spelling.

Keep the [request](0136-lean-requests.md) as a snapshot of the input
bytes and the reply as the method's result. The request site tells us
which call resumed. To learn which bytes changed, inspect the frame
on that edge. Keeping the two events small means an event trace alone
cannot establish the write footprint.

An assumed reply has no method body to supply those writes. Reject
mutable arguments there and at a public proof entry. This covers a
closed example. The bound on the number of bytes read in
[stream.alu](../../examples/stream.alu), dynamic storage and host input
still require separate models.

## Check

Run `cargo test --locked --test lean` and `python3 -Bu tests/lean.py`.
Both possible Boolean inputs return 81. One request reads two bytes
and receives a count of one. The other lends one byte and sees a
cancellation after the write. Check the full four-byte array on
both replies. Add a store to the second byte on success. The return
and event proof must still pass and the array proof must fail.
