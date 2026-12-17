# 1105. Ship byte field operations as a package

## Why does the caller keep only the byte at offset 5?

```sh
rg -n 'byte_fields|key:|fieldEnd|left|right' examples/byte-fields/tests/caller
rg -n 'splitField|fieldEnd|find|asciiWhitespace|trimAscii' examples/byte-fields/src/lib.alu
rg -n 'fn find|return i|data.len' src/library/find.alu
```

The [caller](../../examples/byte-fields/tests/caller/src/main.alu)
reads `b"key: \xff\t::"`. The first colon is at offset 3.
[`fieldEnd`](../../examples/byte-fields/src/lib.alu) searches the
suffix at offset 4. [`find`](../../src/library/find.alu) returns 3,
so `fieldEnd` returns 7. Follow `asciiWhitespace` to see why the
space and tab drop out but `0xff` stays. The trimmed range is `1..2`
within the field and `5..6` within the input.

## Decision

Ship the five functions in `byte_fields` under the
[package rules](0068-packages.md). Keep the byte search in
`core::bytes::find`. The package decides how to split fields and which
bytes count as whitespace. Neither operation needs allocation or host
access.

Keep the bounds in the function signatures. The caller can slice at
the returned offsets without checking them again. It still has to test
for the end of the input before it skips a delimiter. The `from data`
loans on `splitField` and `trimAscii` let `firstValue` return a view
into the caller's row. The caller can overwrite `row[1]` after its last
read of that view.

## Consequences

Searching `core::bytes` alone misses the field rules. Follow the
caller's `byte_fields` import through its
[lock](../../examples/byte-fields/tests/caller/alunan.lock) to `../..`.
The lock records version `0.1.0` and the relative path. Source edits
there still change the program. A reader can inspect the whitespace
rule alongside the caller, but must still follow `find` into core to
see why a missing delimiter yields the input length.

The [package checks](../../examples/byte-fields/README.md#verify-the-package)
exercise the locked caller in the interpreter and as a native executable.
