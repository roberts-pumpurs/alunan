# 0640. Check recovery against the running log reader

## Can the reader skip a damaged delete?

The [second transaction](../../examples/store-log/verify.py) deletes
`k\x00`, puts `x` under that key and deletes the key `x`. If its commit
byte is wrong, can the reader return the valid third transaction?

```sh
rg -n 'HISTORY|def encode' examples/store-log/verify.py
rg -n 'fn (readTransaction|nextOperation|recover)|Stop.Corrupt' examples/store-log/src/decode.alu
rg -n 'recover\(|readTransaction\(|nextOperation\(' examples/store-log/tests/trace
rg -n 'def (capture|replay|mutated_trace)|PATH=' tests/store_trace.py
rg -n 'Trace|accepts|theorem' verification/StoreRecovery.lean
```

Follow the error from `readTransaction` back to `recover`. Both report
`Corrupt` at offset 28. Searching for another magic string could mistake
bytes in a value for a transaction. If the write stops one byte before
the commit, both report `Incomplete` at 28 instead. With the correct
commit at byte 61, the reader returns all three operations together.

## Decision

Compare two scans of the same immutable bytes. Record
`recover.end` and `recover.stop` separately. Starting at zero, record
each successful `readTransaction` with its absolute next offset and
all the operations from `nextOperation`. Keep the kind, key bytes and
value bytes in order. Record the final `readTransaction` error even on
a clean end. The [v1 format](0600-store-log.md) distinguishes a delete
from a put of an empty value. Frame offsets alone lose that distinction.

The [caller](../../examples/store-log/tests/trace/src/lib.alu) uses one
effect to report the bytes. Its [native handler](../../examples/store-log/tests/trace/src/bin/record.alu)
writes them to stdout. Importing `Stdout` can make `alunan run` build a
native executable. The [interpreter handler](../../examples/store-log/tests/trace/src/bin/replay.alu)
instead reads the recorded bytes from stdin and compares each field.
The [driver](../../tests/store_trace.py) disables tool lookup during
that run. This gives one transcript checked by both engines. To see
how an event reaches Lean, follow `Trace.emit` through the two handlers,
`read_trace` and `trace_term`. The caller cannot see private reads
inside `recover`.

A single writer appends valid frames in order. It acknowledges a prefix
only after the filesystem has made all its bytes durable. Reopening
must return a prefix of the same stream at least that long. This allows
a full frame to survive a crash before its acknowledgement. It excludes
holes, reordering and loss of acknowledged bytes. The separate corruption
case assumes a full-length log with a known bad frame after the
acknowledged prefix.

## What Lean proves

The [checker](../../verification/StoreRecovery.lean) takes the proposed
append history, an acknowledgement count, the surviving byte count,
the index of the first damaged frame if any, and a trace. `persists`
checks the sizes and counts against the assumptions above. `check`
compares one read at a time with the next transaction. It computes
the next boundary from the v1 header, operations, checksum and commit
sizes. It checks the reason for stopping when the reads run out.

For any finite history, `transitions` proves that these local checks
give the ordered boundaries and that no further intact transaction fits.
If `accepts` returns true, `atomicRecovery` proves that the operations
are exactly those in the longest complete, intact prefix. Both stop
reasons agree and the recovery offset equals the byte length of that
prefix. `acknowledgedPrefix` proves that taking the acknowledged count
of recovered transactions gives the acknowledged history in order.

These are implications about accepted traces. Lean does not prove that
the Alunan reader produces an accepted trace for every byte string.

## Check

Run the [replay](../../tests/store_recovery.py) at the repository root
with Lean 4.36.0 on the path and a debug compiler.

```sh
ALUNAN="$PWD/target/debug/alunan" python3 -Bu tests/store_recovery.py
```

The runner checks all 81 byte cuts of the 80-byte history and one
corrupt middle frame followed by a valid frame. Each trace goes through
`accepts` with zero through three acknowledgements. At 60 bytes,
counts zero and one pass. Two and three would require bytes that did
not survive. At 61 bytes, the reader can also recover two acknowledged
transactions. Lean checks the concrete equalities with `decide +kernel`.
A fresh import runs the
[axiom audit](../../verification/Audit.lean) on all three theorems.

The driver builds a temporary decoder that returns `Kind.Put` for
deletes. On the full log, both native builds exit zero with the same
offsets and clean end. The changed reader reports two empty puts in place of the deletes.
The interpreter and Lean must both reject that transcript.

The two return types prevent direct extraction. Run these commands
from the repository root to see where export stops.

```sh
A="$PWD/target/debug/alunan"
(cd examples/store-log && "$A" dump-lean --machine --item recover --locked)
(cd examples/store-log && "$A" dump-lean --machine --item readTransaction --locked)
```

The exporter rejects `Recovery` and `Result<Transaction, Stop>`.
The check trusts the compiler, the caller, the conversion of trace
bytes to Lean terms and the independent framing of test inputs.
It leaves arbitrary decoder inputs, CRC detection, filesystem persistence
and compaction open.
