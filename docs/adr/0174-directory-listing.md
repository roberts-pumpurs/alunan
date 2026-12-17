# 0174. List a granted directory in caller storage

Accepted for macOS and Linux.

## Question

If the last filename does not fit, did a visitor already act on the
other files? Can a name containing a newline look like two entries?

```sh
rg -n 'visitDir|readDir|visit\(' src/library/visitDir.alu
rg -n 'list_grant|readdir|closedir|used' src/adr_0071_host_environments/list.c
target/debug/alunan explain --host tests/library/visit-dir.alu
```

The [visitor](../../src/library/visitDir.alu) reads the directory before
the first callback. Follow the [provider](../../src/adr_0071_host_environments/list.c)
for the record boundary and each release. Follow the launcher for
the path behind the grant.

## Decision

Import `readDir` or `visitDir` from `std::fs`. Both require FsList and
Stall. A reachable request needs `ALUNAN_DIR_LIST=managed:/absolute/path`.
The launcher controls that path and its ancestors for the grant's
lifetime. Reject a trailing slash except on the root. Open the final
component as a directory without following a symlink. Each call opens
its own cursor. The grant permits listing only. Reading contents still
requires a separate [read policy](../host/contracts.md).

`readDir(&mut storage)` returns a count bounded by the destination
length. Each entry occupies its original bytes followed by a zero byte.
Skip only `.` and `..`. Include hidden names and symlink names. Never
descend or interpret a name as text. Use the host order. Concurrent
directory changes can affect the result.

The provider closes the cursor before returning. On failure ignore the
buffer, which can contain a prefix of whole entries. `ListError.Full`
means the next name and terminator would not fit. Open, Read and Close
carry the failing errno. OpenClose and ReadClose retain the first errno
and record that release also failed. FullClose carries the release errno.
Do not retry close.

`visitDir(&mut storage, visit)` calls the named visitor once per name
without the terminator. It returns false on the first false reply.
The call needs the visitor's effects. No callback runs on a read or
release failure. This costs storage for every name even if the first
callback would stop. The caller needs no continuation or cursor cleanup.
A connection callback cannot block its worker on this operation.

## Evidence

Run `cargo test --locked directory_listing` and `sh tests/linux.sh`.
The [fixture](../../tests/library/list.py) fills exactly 16 bytes with
four entries including a newline, a hidden file and a link. It checks
early stop and no visits on overflow. The [fault fixture](../../tests/library/list-errors.c)
counts releases after failed cursor setup, enumeration, overflow and
interrupted close.
