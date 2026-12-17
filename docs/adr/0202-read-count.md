# 0202. Check the read count against the borrowed range

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).

## Question

Can `Input.read` report three bytes for `buffer[1..3]` when the caller
owns four bytes?

```sh
rg -n 'n <= into.len|Input.read|Cancelled' examples/stream.alu verification/reads.alu
target/debug/alunan dump-lean --machine --item installed verification/reads.alu
rg -n 'readCount|readReplyFits|returning' verification/Alunan.lean
rg -n 'observed|acceptsCount|countFits|restored' verification/ReadChecks.lean
```

Follow the call marked `.readCount` to the handler. Its first slot holds
the two borrowed bytes. Follow the return to the suspended call to see
which contract applies. The exported result type alone omits the bound.

## Decision

Keep the bound on the installed call in the exported graph. The compiler
already checks that the operation and method agree. Recognize the single
comparison `n <= into.len()` by parameter position and type. Require one
mutable byte slice and a `Result<usize, ReadError>` return. Reject other
refinements. An assumed reply still cannot supply [writes](0198-mutable-handler-input.md).

In Lean, check a successful count against the length of the bytes the
handler returns to the caller. [Range restoration](0197-mutable-ranges.md)
requires that length to equal the borrowed length. An oversized count
stops the machine before the reply. A read error has no count. Restore
the bytes and retain the error, including `Cancelled`.

This check adds no branch to native code. Alunan proves the bound at
compile time. The Lean check also catches a damaged export. The closed
example covers both calls in `reads.alu`. Host input and the stream
loop's dynamic buffer remain outside the proof.

## Check

Run `cargo build --locked`, `cargo test --locked --test lean` and
`python3 -Bu tests/lean.py`.
Removing the bound changes the graph. Changing `Ok(1)` to `Ok(3)` fails
source checking. Change the count to three in the exported graph and
only the request survives. On the original graph, compare the successful
reply with the request snapshot. Check the caller's four bytes after
both success and cancellation.
