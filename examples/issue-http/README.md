# Issue HTTP fixture

Use this loopback server to exercise [issue routes](../issue-api/README.md)
over TCP. It returns fixture data. A POST or PUT changes nothing, and a
later GET cannot retrieve the submitted title. The server has no
authentication or TLS. Use a loopback listener and synthetic data.

Build and run the [server](server/src/main.alu) in this directory.
The launcher chooses the listener address. Keep it on `127.0.0.1`.

```sh
(cd server && alunan build --locked -o ../fixture)
env -i ALUNAN_LISTEN=127.0.0.1:8080 ./fixture
```

In another terminal, send a title that contains a NUL byte. Suppress
the default curl headers that this server rejects.

```sh
printf 'a\000b' | curl -i --http1.1 -H 'User-Agent:' -H 'Accept:' \
    -H 'Issue-Open: true' -H 'Content-Type: text/plain' \
    --data-binary @- http://127.0.0.1:8080/issues
```

Expect `201 Created` and this JSON. Stop the server with Ctrl+C.

```json
{"id":41,"version":1,"title":"a\u0000b","open":true}
```

## Send one request

Use HTTP/1.1 with one space between request line fields, CRLF line
endings and an empty line before the body. The following table lists
the route fields.

| Target | Issue-Open | If-Match | Body |
| --- | --- | --- | --- |
| `POST /issues` | `true` or `false` | Absent | Title |
| `PUT /issues/{id}` | `true` or `false` | Quoted version such as `"7"` | Title |
| `GET /issues/{id}` | Absent | Absent | Empty |

Use `Host: 127.0.0.1` or `Host: localhost` with an optional port
between 1 and 65535. Write the port and length in decimal without
leading zeros.
For POST and PUT, send `Content-Type: text/plain` or
`Content-Type: text/plain; charset=utf-8`. Supply the exact byte count
in `Content-Length`, including zero for an empty title. The body can
contain up to 1,024 bytes of UTF-8, including NUL, CR and LF. Omit
`Content-Type` on GET. Omit its length or send zero.

The only other fields are optional `Connection: close` and
`Authorization`. The fixture ignores credentials. Use printable ASCII
in the head. The parser trims spaces around each value and ignores
ASCII case in field names. It rejects repeated, empty and unknown fields.
The request line, fields and empty line together must fit in 4,096 bytes.

The server returns `200 OK` for GET and PUT. GET always returns version
17 with the title `saved`. PUT checks the syntax of the version and
returns a fixed version and event ID. It cannot detect a stale edit.
Malformed requests and a premature end of input produce
`400 Bad Request`. Each reply includes the JSON byte count and
`Connection: close`. The server allows two seconds to read the entire
request and two more to write the reply. A timeout closes the connection.

## Use the codec

Import `issue_http` as a path dependency. Pass the accumulated request
to `parse(data)`. For `Err(Step.More)`, append bytes and retry.
For `Err(Step.Bad)`, reject the request. On `Ok(request)`, keep the
same bytes for these operations.

1. Use `request.authStart..request.authEnd` for the optional credential.
   Both offsets are zero when the field is absent. Never log the buffer.
2. Call `route(data, &request)`. Check `request.body <= data.len()` before
   slicing. Pass the result of `route` and the title
   `&data[request.body..data.len()]` to the [handler](server/src/fixture.alu).
   Only a successful decode supplies an issue route.
3. Use `header(status, size, &mut dest)` with the encoded JSON size.
   Send the returned prefix of `dest` followed by the JSON bytes.

## Verify

Run these commands in this directory with Alunan on your path.

```sh
alunan fmt --check
alunan check --locked
alunan lint --locked
alunan build --locked
alunan test --locked
(cd server && alunan fmt --check && alunan check --locked && alunan lint --locked)
python3 -B verify.py "$(command -v alunan)"
```

The [verifier](verify.py) expects the compiler to reject the
[tool probe](probes/serve-tool.alu) for the reason in
[ADR 0730](../../docs/adr/0730-issue-http.md). It then runs the server
on a loopback port and compares each response through EOF. The largest
PUT fills the 5,120-byte request buffer and produces 6,254 JSON bytes.
