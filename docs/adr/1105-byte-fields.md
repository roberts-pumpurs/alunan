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

## What changes in HTTP and search?

```sh
rg -n 'trimAscii|locationStart|locationEnd' examples/http-codec/src/head.alu
rg -n 'fieldEnd|splitField' examples/search/src/{scanner.alu,bin/parallel/batch.alu}
```

The [HTTP decoder](../../examples/http-codec/src/head.alu) keeps offsets
for `Location`. It trims each item in a `Connection` header before it
checks for `close`. The [scanner](../../examples/search/src/scanner.alu)
uses `fieldEnd` to find LF and includes it in the piece when present.
[Parallel search](../../examples/search/src/bin/parallel/batch.alu)
uses `splitField` to exclude LF from each worker's match flags.

In private copies of `daf2bd8b`, changing the imports and adding a path
dependency left those calls intact. Search and its glob filter shared
one locked copy of `byte_fields` after the filter replaced its local
slash scan with `fieldEnd`. The HTTP test caller needed an updated lock
because it depends on the decoder.

Before and after the change, native output, diagnostics and exit status
matched for all 26 [HTTP cases](../../examples/http-codec/verify.py)
with block and single-byte reads. Search preserved NUL and `0xff` in
matching lines and found the last line without a final LF. Recursive
search and parallel search with one and two workers agreed on the
files selected by `src/**/main.alu`.

## Verify the migration

Run these commands at the repository root with `ALUNAN` set to the
absolute path of the rebuilt compiler.

```sh
rg -n '^byte_fields =' examples -g alunan.toml
python3 -B scripts/library-inventory/lookup.py "$ALUNAN"
python3 -B examples/byte-fields/verify.py "$ALUNAN"
cargo test --locked --test packages search_text::
```

Besides the package's own test caller, eight manifests declare a direct
dependency. Nineteen existing locks changed
because applications also import packages that use the helpers. For
example, [fetch](../../examples/fetch/alunan.lock) reaches the package
through `http_codec`. The Rust dependencies in the search-regex lock
stayed the same.

For 17 command selections in search, fetch, tasks and the HTTP and
issue packages, the launch inputs, requests, bindings and provider
identities from `explain --host --locked` matched before and after the
import changes. The comparison omits source locations, which moved
when the imports changed. The lookup check rejects all five old names.
