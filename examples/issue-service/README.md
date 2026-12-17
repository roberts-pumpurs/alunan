# Handle an issue request

Add `issue_service = { path = "../issue-service" }` under
`[dependencies]` in a sibling package. The [native caller](tests/caller/src/main.alu)
shows how to use the [handler](src/lib.alu).

```alu
use issue_service::{Access, Response, ServiceError, handleRequest};

let mut dest = [0u8; 6254];
let result = handleRequest(access, method, path, ifMatch, issueOpen, title, &mut dest);
```

Supply the [request fields](../issue-api/README.md#decode-a-request)
and your authorization decision. Pass `Access.Denied` if you lack a
decision. Only `Access.Editor` can create or edit an issue.
`Access.ReadOnly` and `Access.Editor` can fetch one. The handler
takes no credentials and starts no listener.

If you already called `issue_api::decode`, move its result into
`handleDecoded` with the original title bytes. Import both packages
in the caller.

```alu
use issue_api::decode;
use issue_service::handleDecoded;

let decoded = decode(method, path, ifMatch, issueOpen, title);
let result = handleDecoded(access, move decoded, title, &mut dest);
```

Run on the launch thread with `needs Spawn, ChildWait, SignalSend, Stall`.
Grant the [SQLite adapter](../issue-storage/README.md) by absolute path
and use a private working directory. Reuse that directory to reopen
the database. The adapter receives the title in its process arguments.

## Use the result

On success, match the response and check `n <= dest.len()` before
taking `&dest[0..n]`.

| Response | Bytes in the slice |
| --- | --- |
| `Created(n)` | The new issue at version 1. |
| `Fetched(n)` | The saved issue at the time of the read. |
| `Edited(n)` | The committed issue and its event ID. Use the same slice for the response and the notification. |

On error, discard the buffer. No error supplies a notification.

| ServiceError | Meaning |
| --- | --- |
| `Denied` | The caller supplied no access. |
| `Forbidden` | A read-only caller attempted a write. |
| `BadRequest` | The route decoder rejected the request. |
| `Full` | The destination has fewer than 6,254 bytes. |
| `Missing` | The issue does not exist. |
| `Stale` | The expected version differs from the saved version. Fetch again before editing. |
| `Unavailable` | The service could not run the operation or complete a read. |
| `Uncertain` | A write may have committed. Check saved state before retrying. Repeating a create can duplicate the issue. |

[ADR 0731](../../docs/adr/0731-issue-service.md) explains why a lost
reply can look like a rollback.

## Verify

Run these commands in this directory with Alunan on your path.

```sh
alunan fmt --check
alunan check --locked
alunan lint --locked
alunan build --locked
(cd tests/caller && alunan fmt --check && alunan check --locked && alunan lint --locked)
python3 -B verify.py "$(command -v alunan)"
```
