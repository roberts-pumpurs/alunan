# 0510. Decode one issue at a time into caller storage

## Question

If an open issue precedes a malformed closed issue, does the first row
reach stdout?

```sh
rg -n 'fn (report|openIssuesCsv|nextIssue)|issue\.open|Step\.End|writeAll' examples/document-records/{src,tests/caller/src}
```

Start at [main](../../examples/document-records/tests/caller/src/main.alu).
It calls `writeAll` only after [report](../../examples/document-records/tests/caller/src/lib.alu)
returns a byte count. Follow [openIssuesCsv](../../examples/document-records/src/export.alu)
through `nextIssue`. The decoder checks each record before the filter
reads `issue.open`. An error in the closed issue leaves the first row
in scratch storage. The command writes no CSV.

## Decision

Accept the [issue schema](../../examples/document-records/README.md#accepted-json)
as a complete array of UTF-8 JSON objects. The caller owns the source,
one title buffer and the output. The [decoder](../../examples/document-records/src/json.alu)
returns the ID, open flag, decoded title length and next input position.
[`Step.End`](0511-record-payloads.md) confirms the closing bracket and the end of the document.

Keep the byte positions in the original body. For example, the escape
`\u00e9` takes six bytes in the body and two in the title buffer.
An error after that escape must still point into the body.

## Tradeoffs

A title can contain escapes, so a slice of the input cannot always
represent its text. Reusing the buffer bounds title storage by the
longest decoded title. A caller that keeps a title must copy it before
the next step. To trace the title of a particular row, follow
`issue.titleLen` into the [CSV writer](../../examples/document-records/src/csv.alu)
and `issue.next` back to the decoder. Searching for the literal title
can miss an escaped spelling.

The command buffers the body and the CSV so it can reject a bad final
record before any write. Both buffers limit document size. A caller
that writes each selected row as it decodes can use a smaller output
buffer, but a later error can leave a partial report.
