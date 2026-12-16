# What can Alunan std promise on macOS?

## Scoped opens

Pass a relative path and the grant's directory descriptor to
[openat](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/open.2#L251-L270). `O_RESOLVE_BENEATH` rejects a lookup
that escapes the directory. Add `O_NOFOLLOW_ANY` when the grant forbids
symlinks in every component. Neither flag excludes hard links to files
also named outside the grant. Apple documents `O_UNIQUE` separately
for that check at open time.

The manual gives no minimum macOS version for these flags. Require
known support on the deployment target or reject the operation.
A path checked before the open can change before the kernel uses it.

## Append and close

Open with [O_APPEND](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/open.2#L164-L167) so the kernel selects the
end of the file for each write. Check the [byte count](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/write.2#L161-L168).
If a short write splits a log line across calls, another writer can
append between them. An append grant should expose only append operations.

Explicit close should consume the handle and report errors.
[close](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/close.2#L97-L118) can report `EIO` for an earlier write.
Apple lists `EINTR` without promising that the descriptor stays open.
Retrying by number risks closing a descriptor another thread has acquired.

## Broken pipes

Before writing to an owned pipe or socket, check that
[fcntl(fd, F_SETNOSIGPIPE, 1)](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/fcntl.2#L246-L258) succeeds.
Then std can report [EPIPE](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/write.2#L251-L258) without changing
the process's signal disposition. For inherited output, agree with
the host on who controls that setting before promising a returned error.

## Durability

[fsync](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/fsync.2#L48-L82) can leave data in the drive's cache.
[F_BARRIERFSYNC](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/fcntl.2#L207-L229) orders writes across the
barrier. Data can still be volatile when it returns.
[F_FULLFSYNC](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/man/man2/fcntl.2#L230-L245) also requests a device flush.
Report failure if the filesystem rejects the request. Apple documents
drives that ignore it, so even success cannot guarantee survival after
power loss on every device.
