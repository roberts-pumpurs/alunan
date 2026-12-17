# Split and trim byte fields

Add [`byte_fields`](alunan.toml) to a sibling application's `alunan.toml`.

```toml
[dependencies]
byte_fields = { path = "../byte-fields" }
```

Run `alunan check` in the application and commit its updated `alunan.lock`.
Keep the library at the same relative path when you copy the application.
The [library](src/lib.alu) has no package dependencies and needs no
allocator or host grants.

## Borrow a field

```alu
use byte_fields::{splitField, trimAscii};

fn firstValue(data: Bytes) -> Bytes from data {
    trimAscii(splitField(data, b','))
}
```

`splitField` returns the bytes before the first delimiter. To read more
fields, compare the **untrimmed** field length with the input length.
If they match, stop. Otherwise, skip the field and one delimiter.
An empty suffix yields one empty field, so `a,,` has three fields.

`trimAscii` strips spaces and bytes `0x09` through `0x0d` at both ends.
Both functions borrow the input. Finish reading the result before you
write to the buffer again.

## Keep byte offsets

Import `use byte_fields::{fieldEnd, trimAsciiStart, trimAsciiEnd};`.
Pass a `start` no greater than `data.len()` to
`fieldEnd(data, start, delimiter)`. It returns the delimiter's index
in `data`, or `data.len()` if the search misses.

For `field = &data[start..end]`, compute `left = trimAsciiStart(field)`
and `right = trimAsciiEnd(field, left)`. The compiler checks that
`&field[left..right]` is in bounds. Add `start` to each offset to locate
the trimmed field in `data`, as the [caller](tests/caller/src/main.alu) does.

## Verify the package

Run these commands at the repository root with Alunan on your path.

```sh
(
    set -e
    cd examples/byte-fields
    alunan fmt --check
    alunan check --locked
    cd tests/caller
    alunan fmt --check
    alunan check --locked
    alunan run --locked
)
python3 -B examples/byte-fields/verify.py "$(command -v alunan)"
```

The [verifier](verify.py) copies the caller and library to a temporary
directory. It compares all five functions with Python byte operations
in the interpreter and native code. It also checks that the compiler
rejects an invalid start, a write to a buffer while a view is still
in use, a missing caller lock and a missing library manifest.
