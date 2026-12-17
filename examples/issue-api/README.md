# Issue requests and responses

The `issue_api` package accepts request fields as byte slices. It needs
only core and a 64-bit target. The [importing package](tests/caller/alunan.toml)
shows the path dependency. Its [caller](tests/caller/src/lib.alu) uses
fixed storage results to exercise the API.

## Decode a request

Call `decode(method, path, ifMatch, issueOpen, title)` after HTTP framing.
Pass the exact request target, including any query. Reject duplicate or
empty `If-Match` and `Issue-Open` fields before the call. Use `b""` for
each absent field. The decoder takes the field values without the names
or surrounding HTTP whitespace.

| Method and target | If-Match | Issue-Open | Body | Successful route |
| --- | --- | --- | --- | --- |
| `POST /issues` | Absent | `true` or `false` | Title | `Route.Create(open)` |
| `GET /issues/{id}` | Absent | Absent | Empty | `Route.Fetch(id)` |
| `PUT /issues/{id}` | One quoted version, such as `"7"` | `true` or `false` | Title | `Route.Edit(edit)` |

Methods, paths and field values are case sensitive. IDs and versions use
decimal digits without signs or leading zeros. Their range is 1 through
9223372036854775807. Queries and trailing slashes fail. The entire
`text/plain` body is the title. Preserve all 0 to 1,024 UTF-8 bytes,
including NUL and line breaks.

Handle [RequestError](src/routes.alu) before calling storage. A PUT can
fail with `MissingVersion` or `InvalidVersion`. For an edit, pass
`edit.id`, `edit.expected`, the original title and `edit.open` to storage.
Storage must compare the expected version with the current version in
the transaction. The decoder cannot detect a stale version.

## Render a saved issue

Use the values returned by storage. Both [writers](src/json.alu) take
`usize` numbers, a `Bytes` title, a `Bool` flag and a mutable byte slice.
The same limits apply to input and output. Event IDs use the issue ID range.

- For creation and lookup, call `issueJson(id, version, title, open, &mut dest)`.
- After a committed edit, call `editJson(id, version, title, open, eventId, &mut dest)`.
  Use the same JSON for the HTTP response and the notification.

On `Ok(n)`, send `&dest[0..n]`. The writer adds no newline. An edit
with a NUL in the title produces this JSON.

```json
{"id":42,"version":8,"title":"a\u0000b","open":false,"eventId":301}
```

A 6,254-byte buffer holds the largest edit. A shorter buffer works
when the encoded object fits. All errors leave the buffer unchanged,
including `JsonError.Full`. [ADR 0720](../../docs/adr/0720-issue-routes.md)
explains the memory cost.

## Verify the package

Run these commands here with the compiler on your path.

```sh
alunan fmt --check
alunan check --locked
alunan lint --locked
alunan build --locked
alunan test --locked
(cd tests/caller && alunan fmt --check && alunan check --locked && alunan lint --locked)
python3 -B verify.py "$(command -v alunan)"
```

The [verifier](verify.py) parses native output with Python's JSON
decoder. The [interpreter entry point](tests/caller/src/bin/compare.alu)
compares the same bytes in memory because importing the stdout writer
would select native execution. Both commands check the exact rejection
status and retry each valid input with one byte too little output space.
