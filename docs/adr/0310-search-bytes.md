# 0310. Borrow search fields and render matches into caller storage

## Question

Why does the [caller](../../tests/packages/search-text.alu) expect
`src:11:\xffx\n` after an empty field? When can it reuse `out`?

```sh
rg -n 'splitField|Match |render\(|trimAscii|formatMatchInto|actual' tests/packages/search-*.alu
rg -n 'splitField|fieldEnd|trimAscii|formatMatchInto|formatInto\(' examples/byte-fields/src src/library
```

Follow `start` past each delimiter. The first field contains the two
bytes of `é` between a space and a tab. Its delimiter is at byte 4.
The next delimiter is at byte 5, so the second field is empty.
The third field starts at byte 6. The [library](../../tests/packages/search-match.alu)
trims the space and carriage return. The byte `0xff` survives.

## Decision

Import [`splitField`](../../examples/byte-fields/src/lib.alu) from the
[byte_fields package](1105-byte-fields.md) to borrow the prefix
before the first delimiter. Use `fieldEnd` for an absolute byte offset.
It calls `find` on the suffix and adds the starting offset. The caller
must prove that the start fits the input. The result lies between the
start and the input length, inclusive.

An empty input has one empty field. After a trailing delimiter, process
the empty suffix once. Stop at the input length before adding one.
This keeps the end test in the caller and avoids a sentinel past the
largest possible offset. A line reader can skip that last empty field.

The caller decides whether to trim. Searching for the formatter alone
will miss that choice. Follow the slice passed to it. Trimming ASCII
whitespace removes bytes 9 through 13 and 32 at either end. To keep
the offsets, pass the result of `trimAsciiStart` to `trimAsciiEnd`.
The end never precedes the start, even in an all-space field.

[`formatMatchInto`](../../src/library/formatMatchInto.alu) writes
`path:line:text\n`. The caller supplies the line number. Paths and
text can contain colons or LF, so a parser cannot always recover the
original fields.

On `Full`, the entire destination stays unchanged. To see why, follow
`digitsStart` and `digitsLimit`. The formatter reserves the path, both
colons, the text and LF by subtracting from the available space. It
then calls [`formatInto`](../../src/library/formatInto.alu), which counts
decimal digits before writing any. Once the digits fit, the remaining
copies cannot fail.

On success, the count includes LF. The formatter leaves the unused
suffix untouched. Borrow only the written prefix. After its last read,
the next match can reuse the array without allocating.

## Retaining matches

The example passes one `Match { line, start, end }` at a time. Its
offsets carry no loan. The caller must keep the original input available
and unchanged. The range check in `render` proves that the slice fits.
It cannot tell whether the caller supplied the right file.

```sh
rg -n 'RecordSlice|enum View' src/adr_0059_compiler_data.rs
rg -n 'View::Bytes|identity::brand' src/adr_0026_owned_strings.rs
```

A borrowed record slice has no capacity to grow. The parameter in
`Buffer<A>` identifies the allocator. Its append operation takes bytes.
A growable sequence needs storage for typed elements with the size
and alignment of `Match`. Append must preserve prior records on failed
growth. Check indexing against the initialized count, prevent growth
during a live borrow, and release the allocation through its allocator.
Exercise those operations in both engines once typed storage lands.

## Checks

```sh
cargo test --locked --test packages search_text::
```

The [package tests](../../tests/packages/search_text.rs) run the
workspace example and the [capacity test](../../tests/library/match-format.alu)
with only core imports so `run` selects the interpreter. Both engines
compare each output prefix with the expected bytes. The checker
rejects a second render before the last read and a slice without its
upper bound. The [field printer](../../tests/library/byte-fields.alu)
imports `Stdout`, so its output check runs natively.
