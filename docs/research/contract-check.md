# Where should a length error appear?

Run the [length model](contract_check.py) for the `prefix` example
in [ADR 0057](../adr/0057-contract-diagnostics.md).

```sh
uv run --script docs/research/contract_check.py
```

Each row is a complete example. The body must meet its promise for
every count `n` that fits the buffer. The caller knows the buffer has
at least four bytes and asks for four. It sees only the promise.

| Body returns | Promised length | Caller needs | Check |
| --- | --- | --- | --- |
| First `n` bytes | Exactly `n` | Read byte at index 3 | Pass |
| Empty slice | Exactly `n` | Read byte at index 3 | Reject the return |
| First `n` bytes | At most `n` | Read byte at index 3 | Reject the read |
| Whole buffer | At least `n` | Read byte at index 3 | Pass |
| Whole buffer | At least `n` | Exactly four bytes | Reject the binding |

The last two rows explain the limit of checking the current program.
Suppose the input is `b"abcde"`. Reading the fourth byte succeeds.
Writing the whole result sends five bytes. Only the writer needs
exactly four. Put that requirement at the writer so a search for
`b.len() == 4` finds the reason for the error.

```text
let bytes: { b: &[u8] | b.len() == 4 } = prefix(buffer, 4)
write(bytes)
```

The model uses Z3 over unsigned 64-bit lengths. It checks each example
independently and rejects an inconclusive proof. It models the length
conditions directly. It cannot check which bytes a slice contains.
