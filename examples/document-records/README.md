# Export open issues as CSV

Run the [caller](tests/caller/src/main.alu) in `examples/document-records` with Alunan on `PATH`.

```sh
printf '%s' '[{"id":7,"title":"Fix a, b","open":true},{"open":false,"id":8,"title":"Done"}]' |
    (cd tests/caller && alunan run --locked --bin caller)
```

The command writes two lines. Both end with CRLF.

```csv
id,title
7,"Fix a, b"
```

## Decode a response body

Add `document_records = { path = "../document-records" }` under
`[dependencies]` in a sibling package. Collect the decoded HTTP body
in a bounded buffer. Check that the response is complete before you
pass the body to the [exporter](src/export.alu). Exclude headers and
chunk framing. The library uses core and needs no host grants.

```alu
use document_records::{CsvError, DecodeError, openIssuesCsv};

fn exportBody(body: Bytes, csv: &mut [u8])
    -> Result<{ n: usize | n <= csv.len() }, DecodeError | CsvError> {
    let mut title = [0u8; 1024];
    openIssuesCsv(body, &mut title, &mut csv)
}
```

On success, publish `&csv[0..n]`. On error, discard the output.
The buffer can contain the header and earlier rows. A short CSV
buffer returns `CsvError.Full`. A decode failure returns
`DecodeError.At(offset, problem)`. The zero-based byte offset refers
to the original body and can equal its length at end of input.
A duplicate key points to its opening quote. A missing field points
to the closing brace. ID overflow points to the first digit that
exceeds the limit. If a decoded escape exceeds title capacity,
the offset points to its backslash.

The [stdin reader](tests/caller/src/lib.alu) requests up to 31 bytes
per read. It accepts 16,384 body bytes and probes one byte beyond
that limit. It reserves 1,024 bytes for each decoded title and
reuses that storage across records. The command reserves 16,384
bytes for CSV. A malformed or oversized document produces no stdout.
The command reports the byte offset on stderr and exits with status 2.

## Accepted JSON

Supply one UTF-8 array. Each object must contain exactly these fields
in any order. Names are case sensitive after JSON escape decoding.

| Name | Accepted value |
| --- | --- |
| `id` | A decimal integer that fits the target's `usize`. Use `0` or a nonzero digit followed by digits. Signs, leading zeros, fractions and exponents fail. |
| `title` | A string whose decoded UTF-8 bytes fit in the title buffer. Empty strings are valid. |
| `open` | The literal `true` or `false`. |

Strings accept JSON escapes, including `\uXXXX` and paired UTF-16
surrogates. The decoder rejects raw control characters, invalid UTF-8,
lone surrogates, unknown keys, duplicate keys and missing fields.
It checks closed issues too. Only JSON whitespace can follow the array.

The exporter preserves input order. If no issue is open, the
exporter writes just the header. Each row has a decimal ID and a title.
A comma, quote, CR or LF makes the writer quote the title. It doubles
embedded quotes and preserves line breaks.

## Select records yourself

Call `nextIssue(body, 0, &mut title)` to start. Match the returned
`Step` after handling any decode error. In `Step.Record(issue)`, read
`issue.id` and `issue.open`. Check `issue.titleLen <= title.len()`
before slicing `&title[0..issue.titleLen]`. The next call overwrites the
title. To write one row without the header, pass those UTF-8 bytes to
`csvRow(id, titleBytes, &mut dest)`. The writer trusts the decoder's
UTF-8 check. If the row does not fit, it leaves `dest` unchanged.

Call `nextIssue` again with the same body and `issue.next`. The first
call checks UTF-8 for the whole body. Later calls rely on that check.
Do not start at an arbitrary byte or switch bodies mid-array. Continue
until `Step.End` confirms the closing bracket and trailing whitespace.
Only then has the decoder checked the whole document.
[ADR 0510](../../docs/adr/0510-document-records.md) explains the storage choice.

## Verify the package

```sh
alunan check --locked
alunan build --locked
alunan test --locked
alunan lint --locked
alunan fmt --check
(cd tests/caller && alunan check --locked && alunan lint --locked && alunan fmt --check)
python3 -B verify.py "$(command -v alunan)"
```

The [verifier](verify.py) compares the native command with Python's
`json` and `csv` modules. The [interpreter](tests/caller/src/bin/compare.alu)
reads a two-byte big-endian length, the expected CSV or decimal error
offset, and the same body. It compares the result in memory because
stdout and stderr select the native runner.
