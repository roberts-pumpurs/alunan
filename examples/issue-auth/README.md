# Temporary roles for local issue tests

Use `issue_auth` on the launch thread of a trusted local example.
The [caller](tests/caller/src/main.alu) imports the package with a
[path dependency](tests/caller/alunan.toml).

## Issue and check a pair

1. Allocate two 31-byte arrays. Call `issue(&mut reader, &mut editor)`.
   Stop on `Err`. Both buffers stay unchanged on failure.
   On success, `sessions` borrows both buffers until its last use.
2. Keep the two outputs private. Each contains the complete value of one
   `Authorization` field. Give the first to the read-only test client
   and the second to the editor. Keep them out of URLs, logs and files.
3. For each request, call `authorize(&sessions, field)` with the exact
   field value. Pass `b""` for an absent field. Reject repeated fields
   before this call. Case, spaces and base64 padding must match.
4. Map `Role.Denied`, `Role.ReadOnly` and `Role.Editor` to the corresponding
   service access variants. A role applies to this request only.

Both fields expire five minutes after issuance. Checks use `MonoNow`.
Issuance also needs `Entropy`. Discard the pair and both fields on
restart. Issue a fresh pair. [ADR 0732](../../docs/adr/0732-issue-sessions.md)
explains the clock and host assumptions.

## Verify

Run these commands in this directory with the native compiler on your path.

```sh
alunan fmt --check
alunan check --locked
alunan lint --locked
alunan build --locked
(cd tests/caller && alunan fmt --check && alunan check --locked && alunan lint --locked)
python3 -B verify.py "$(command -v alunan)"
```

The [verifier](verify.py) builds a private copy of the caller. It checks
both roles with the native clock and random source. Removing either
required effect must fail the build. A second executable uses a
[test host](tests/host.c) to deny each operation and set the time one
nanosecond before expiry, at expiry and one nanosecond after it.
Two separate runs use different synthetic draws to check restart.
The verifier checks exit codes and requires both output streams to stay
empty.
