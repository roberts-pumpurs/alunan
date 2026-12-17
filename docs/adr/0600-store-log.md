# 0600. Commit one batch of store operations per log frame

## Does an interrupted delete erase a key?

The [caller](../../examples/store-log/tests/caller/src/main.alu) first
puts a value under the two bytes `k\x00`. Its second transaction deletes
that key, puts `x` under it and deletes another key. What can a reader
observe if the log stops one byte before the second commit?

```sh
rg -n 'fn history|Kind.Delete|fn replay|nextOperation' examples/store-log/tests/caller/src
rg -n 'fn (append|readTransaction|recover)|crc32|Stop.Incomplete' examples/store-log/src
rg -n 'HISTORY|cut in|changed byte' examples/store-log/verify.py
```

At 60 bytes, only the first 28 bytes count. The first value survives.
Byte 61 completes the second frame and makes all three operations
available in order. Follow `readTransaction` through the commit, checksum
and operation checks before following the cursor into `nextOperation`.
Offsets let the caller borrow a key and a value without copying them.
The compiler checks slice bounds. To check that those offsets still
refer to the validated transaction, follow the caller's `data` argument
through both calls. The cursor holds no loan on the input.

## Decision

Use one frame per transaction. A commit per operation would let a reader
apply the delete before receiving the replacement. A single frame lets
the reader validate the whole batch before returning a cursor. Walking
the operations again costs a second pass over their headers. It avoids
allocating an operation list or asking the caller to roll back a partial
batch.

All integers are unsigned and big-endian. The [writer](../../examples/store-log/src/encode.alu)
emits these fields in order.

| Bytes | Contents |
| --- | --- |
| 3 | Magic `AL` and version byte `01` |
| 2 | Body length `n`, 5 through 65,535 |
| 2 | `65535 - n` |
| `n` | One or more operations |
| 4 | CRC-32 of the seven header bytes and the body |
| 1 | Commit byte `!` (hex `21`) |

Each operation starts with a one-byte tag, a two-byte key length and a
two-byte value length. The key bytes precede the value bytes. Put has
tag 1. Delete has tag 2 and requires a zero value length. Empty keys,
empty puts, repeated keys and arbitrary byte values are valid. The
five-byte operation headers count toward the body limit. A single
operation can carry at most 65,530 bytes of key and value combined.

The compiler proves that `readShort` returns at most 65,535, so adding
the 12 framing bytes fits even a 32-bit `usize`. The length complement
catches a single damaged length byte before the reader waits for a
longer body. The [CRC](../../examples/store-log/src/format.alu)
uses reflected polynomial `0xedb88320`, initial value `0xffffffff`
and final XOR `0xffffffff`, as in Python's `zlib.crc32`. The reader
checks the commit byte separately. Different inputs can have the same CRC.
The check cannot authenticate the writer, detect
reordered valid frames or distinguish loss of a whole final frame
from a clean end.

## Recovery boundary

Start at byte zero. The [reader](../../examples/store-log/src/decode.alu)
stops at the first unaccepted frame. `Recovery.end` is the byte just
past the last complete transaction, or zero if none completed.

| Stop | Meaning |
| --- | --- |
| `End` | The input ends on a frame boundary. |
| `Incomplete` | A frame needs more bytes. A prefix of a valid append can end here. |
| `Corrupt` | A checked field, operation, checksum or commit is invalid. |

The reader checks the available header bytes first. It waits for the
whole frame before checking the commit byte, CRC and operations.
Never scan past an error for another magic string. A value can contain
an entire valid frame. A short tail alone cannot establish that its
missing bytes would have completed a valid transaction. Recovery assumes
that interruption leaves a prefix of the bytes being appended. This
decision gives no filesystem ordering, atomic write or durability guarantee.

The [comparison](../../examples/store-log/verify.py) checks every byte
cut of one three-transaction history against both engines. It compares
the ordered key and value bytes as well as the frame boundaries and stop
reason. The [package instructions](../../examples/store-log/README.md)
give the commands and caller contract.
