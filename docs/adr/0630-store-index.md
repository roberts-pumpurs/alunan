# 0630. Rebuild an ordered index over complete log transactions

## Can a delete in a rejected transaction hide an earlier value?

The [comparison](../../examples/store-index/verify.py) puts byte `ff`
under the empty key. A second frame deletes that key and ends with an
invalid delete that carries a value. Its checksum is correct. A third
frame is valid. Which value does a lookup return?

```sh
rg -n 'HISTORY|bad_op|delete with value|def replay' examples/store-index/verify.py
rg -n 'fn (rebuild|lookup|entryAt)|readTransaction|nextOperation|Kind.Delete|put\(' examples/store-index/src
rg -n 'fn (readTransaction|nextOperation)|crc32|operation\(' examples/store-log/src/decode.alu
```

Follow [readTransaction](../../examples/store-log/src/decode.alu) past
the checksum. It validates every operation before it returns a cursor.
[Rebuild](../../examples/store-index/src/lib.alu) stops at that frame
with `Stop.Corrupt`. It never sees the delete or the later frame.
The [caller](../../examples/store-index/tests/caller/src/main.alu)
checks that replay stops at byte 39. Both `entryAt` and `lookup` still
return the original value range `26..27`. A torn second frame leaves
the same entries and reports `Stop.Incomplete`. The
[log format](0600-store-log.md) defines the order of the checks.

The cursor reads the same bytes a second time. This costs a second pass
over the operation headers, but the index needs no rollback log. The
frame size bounds the number of cursor steps. Each operation takes at
least five bytes. Only the cursor decides where the operations end.

## Keep the last put for each key

Store the absolute key and value spans of each live put. An entry holds
four `usize` offsets. Compare keys as byte strings, including empty keys,
embedded zeroes and invalid UTF-8. Replacing a key updates both spans.
A reader can request `valueEnd - valueStart` bytes at `valueStart`.
A compactor can walk the live entries in key order and copy both ranges.

```sh
rg -n 'fn (compare|search|put|delete|find)|appendGrowing|entries\[|live' examples/ordered-bytes/src
rg -n 'fn put|appendGrowing|entries\[' tests/programs/ordered-slots.alu
```

Key lookups and updates use the same binary search in
[ordered_bytes](../../examples/ordered-bytes/src/lib.alu). A hit gives
a slot below the live count. A miss gives the insertion position.
Insertion uses [checked assignments](0381-sequence-assignment.md) to
shift larger keys right, starting at the last live entry. Deletion
shifts them left and shortens the live prefix. The next insert can
reuse the retired slot. Storage tracks the largest live set during
replay. A single insert or delete can move every live entry.

The compiler accepts a [sequence](0380-typed-sequences.md) as a return
value but rejects it as a struct field. The caller owns the sequence.
`Index` holds the private live count, the accepted byte count and the
stop reason. Searching for `items()` alone can lead to the wrong count.
Follow `entryAt` and `lookup` to see which slots are live. Check that the
caller passes the sequence from the same rebuild and the original log.
The types cannot tie those three arguments together.

## Discard the whole index on allocation failure

A failed insert can follow successful updates in the same frame.
`rebuild` keeps the sequence local until replay finishes. It frees the
sequence on failure and returns `OutOfMemory`. The caller receives no
partial result and can retry from the original bytes.

```sh
rg -n 'Sequence.free|Arena.fixed|pool.reset|exercise' examples/store-index
rg -n 'release_order|requests|releases' tests/native_host.c
```

The [growth caller](../../examples/store-index/tests/growth/src/main.alu)
puts one key in the first frame and four more in the second.
On a 64-bit target the first three blocks cost 32, 64 and 128 bytes.
The fixed arena reclaims space only at reset. At 224 bytes it refuses
the eight-entry block. Both engines check the failure result and retry
with the system allocator.
The native test host refuses each system allocation in turn and checks
the address of every release.

Run the [package checks](../../examples/store-index/README.md#verify-the-index)
to compare both engines with a Python dictionary. These tests cover
in-memory replay. They assume an unchanged log and make no claim about
file replacement, concurrent access or durability.
