# 0720. Require a version before dispatching an issue edit

## Question

Can a PUT without `If-Match` reach the edit branch of the issue caller?

```sh
rg -n 'enum Route|fn (decode|version|positiveDecimal)|edit\.expected|Route\.Edit' examples/issue-api/{src/routes,tests/caller/src/lib}.alu
```

Follow the PUT path in [decode](../../examples/issue-api/src/routes.alu).
After the ID check, `version` rejects an absent or unquoted field.
`positiveDecimal` checks each digit and the range before multiplication.
Only a successful parse supplies `EditRequest.expected`. The
[caller](../../examples/issue-api/tests/caller/src/lib.alu) returns on
each error before it matches the route. Its edit arm checks the expected
version against a fixture. The [storage transaction](0710-issue-storage.md) compares that
version with the saved issue before updating the row.

## Decision

Use a [record payload](0511-record-payloads.md) for `Route.Edit`.
Creation and lookup have no version field to initialize or ignore.
Use `u64` for the issue ID, version and event ID throughout the API and
[storage](../../examples/issue-storage/src/lib.alu). SQLite limits each
to a positive signed 64-bit integer, even on targets with 32-bit slice
offsets. The parser bounds the prefix before multiplying by ten, then
checks the final value against the SQLite limit.
Keep the title in the caller's request body. The
[wire contract](../../examples/issue-api/README.md#decode-a-request)
puts the open flag in a separate header so even an empty body represents
a complete title.

The existing [issue decoder](../../examples/document-records/src/json.alu)
expects an array and requires an ID in each object. Creation has no ID
yet. A plain UTF-8 body avoids a second JSON schema and an unescape
buffer. To trace the title, follow the original byte slice through the
caller. The route carries no loan, so the caller must keep those bytes
unchanged until storage consumes them. The HTTP adapter must also
distinguish absent headers from empty or repeated fields.

## Render the committed values

```sh
rg -n 'fn (issueJson|editJson|writeJson|escape)|eventId|copyBytes' examples/issue-api/src/json.alu
```

Follow the [writers](../../examples/issue-api/src/json.alu) to
`writeJson`. Only `issueJson` passes zero for the internal event ID.
`editJson` requires a positive ID from the caller. A service can use one
encoded edit for the response and the notification. Neither writer
chooses a version or publishes an event.

The writer checks the saved title independently because a lookup has
no request title. Each control byte can expand to six bytes. The
largest edit needs 6,144 bytes for the title and 110 for the remaining
JSON, including three 19-digit numbers and `false`. A fixed local buffer
costs 6,254 bytes and one copy into caller storage. In exchange, even a
one-byte shortage leaves the destination unchanged. The
[largest edit test](../../examples/issue-api/tests/json.alu) checks both
sides of that limit.
