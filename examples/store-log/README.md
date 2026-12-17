# Store transaction log

Add `store_log = { path = "../store-log" }` under `[dependencies]` in a
sibling package. The library uses core and caller storage. See
[ADR 0600](../../docs/adr/0600-store-log.md) for the binary format.

## Append a transaction

Pass `append(&mut dest, at, source, ops)` a nonempty slice of
`Operation` records. Each record selects half-open ranges
`keyStart..keyEnd` and `valueStart..valueEnd` in the same `source`.
Use `Kind.Put` to store a value, including an empty value. Use
`Kind.Delete` with an empty value range to remove a key.

Start with `at = 0` for an empty log. Use the returned absolute offset
for the next append. Only `dest[0..next]` contains the resulting log.
The writer trusts the caller's choice of offset. It leaves the entire
destination unchanged on error.

| Error | Cause |
| --- | --- |
| `EncodeError.Invalid` | Empty batch, invalid range or delete with a value |
| `EncodeError.TooLarge` | Encoded body exceeds 65,535 bytes |
| `EncodeError.Full` | Offset outside the destination or too little remaining space |

## Read a log

Call `recover(data)` to find the accepted prefix and why scanning
stopped. Use `end` as the next write offset after a clean end or after
discarding an incomplete tail. Report corruption separately.

To replay transactions, call `readTransaction(data, at)` starting
at zero. On success, save `tx.next` as the next frame offset. Call
`nextOperation(data, &mut tx)` until `Err(Stop.End)`. Each returned
operation uses absolute offsets into `data`. Check the ranges before
borrowing each slice, as in [the caller](tests/caller/src/main.alu).
Keep the same log bytes and leave the cursor fields unchanged between
calls. The final `readTransaction` error gives the same stop reason as
`recover`. Replay alone suffices when you also need the operations.

## Verify the package

Run these commands from this directory with `ALUNAN` set to the absolute
path of the compiler.

```sh
"$ALUNAN" fmt --check
"$ALUNAN" check --locked
"$ALUNAN" test --locked
(cd tests/caller && "$ALUNAN" fmt --check && "$ALUNAN" check --locked)
python3 -B verify.py "$ALUNAN"
```

Python sends independently encoded frames and expected operation
histories to the caller on stdin. The caller compares bytes in memory
because writing to stdout would make `alunan run` select native code.
The check runs the same inputs through the interpreter and the built
binary. It changes each byte of a middle frame in turn and supplies
malformed operations with correct checksums.
