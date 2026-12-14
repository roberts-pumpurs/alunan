# Who owns the file after a failed close?

Search for `File.close(move file)` in [grep's example](../adr/0018-finish.md).
Under A, the call consumes the file even on failure. Under B, every failure
returns `(File, CloseError)`. Follow `finish` into `Cleanup` and `Both`.
Under B, the caller must [release or transfer](../adr/0014-explicit-cleanup.md)
the file in either case. [ADR 0019](../adr/0019-cleanup-ownership.md)
adopts A for ordinary files.

## What does a close error tell the caller?

Rust's [`File`](https://doc.rust-lang.org/std/fs/struct.File.html) ignores
close errors in `Drop`. [`sync_all(&self)`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all)
can report pending write errors while the file is open. It leaves the
eventual close unchecked.

[Adam Reeve](https://github.com/pola-rs/polars/issues/21002) reported that
Polars lost close errors when writing Parquet files to network shares.
He wanted to see those errors without paying for a sync on every file.
Polars [added an explicit close on Unix](https://github.com/pola-rs/polars/pull/21588).
A user in the same report confirmed that the change helped with failures
on NFSv4.2 under load.

[John Goerzen](https://github.com/rust-lang/rust/issues/98338#issuecomment-1162006056)
gave an example where the error alone suffices. A worker can leave the job
on the queue even if it can never use that descriptor again.

At the [Rust library API meeting](https://hackmd.io/@rust-libs/Sy4uTYhZWl)
in December 2025, the8472 warned that callers could mistake a successful
close for proof that writes reached storage. On February 3, 2026, the
[team declined the proposed `File::close(self)`](https://github.com/rust-lang/libs-team/issues/705#issuecomment-3843647837).
It found close error reporting too unreliable for a portable API.
For example, if two descriptors refer to the same open file, closing the
first can succeed before the filesystem reports a write error. The team
considered whether to expose close errors at all. It chose neither A nor B.

## When can the caller recover an owner?

In Rust's checked teardown discussion,
[kamalmarhubi](https://github.com/rust-lang/api-guidelines/discussions/61#discussioncomment-233356)
proposed returning the owner in `Err` so callers could retry without a
closed state on the original type.
[`BufWriter::into_inner`](https://doc.rust-lang.org/std/io/struct.BufWriter.html#method.into_inner)
works this way. If writing the buffer fails,
[`into_parts`](https://doc.rust-lang.org/std/io/struct.IntoInnerError.html#method.into_parts)
returns the error and the buffered writer. The operation has yet to close
any file.

[`rusqlite::Connection::close`](https://docs.rs/rusqlite/latest/rusqlite/struct.Connection.html#method.close)
uses B directly. It returns the connection alongside the error.
[`sqlite3_close`](https://www.sqlite.org/c3ref/close.html) leaves a
connection open when an unfinished statement causes `SQLITE_BUSY`.

## What survives a failed write?

I ran this example with Rust 1.96.1. The eight-byte buffer accepted
the whole line, but the destination could hold only two bytes.

```rust
use std::io::{BufWriter, ErrorKind, Write};

fn main() {
    let mut dst = [0u8; 2];
    let mut out = BufWriter::with_capacity(8, &mut dst[..]);
    out.write_all(b"bark\n").unwrap();
    let (err, out) = out.into_inner().unwrap_err().into_parts();
    assert_eq!(err.kind(), ErrorKind::WriteZero);
    let (_, remaining) = out.into_parts();
    assert_eq!(remaining.unwrap(), b"rk\n");
    assert_eq!(&dst, b"ba");
}
```

In a second run I replaced everything after `write_all` with `drop(out)`
and the final assertion. The destination still held `ba`. The caller
received neither the error nor the remaining bytes.
[`BufWriter` documents this behavior](https://doc.rust-lang.org/std/io/struct.BufWriter.html).
This tests a buffer write. No operating system file was involved.

## What survives a failed file close?

[Kixunil](https://github.com/rust-lang/api-guidelines/discussions/61#discussioncomment-233366)
described the risk of retrying a file close. If the OS releases the descriptor
before reporting an error, another thread can reuse its number. A retry
then closes that thread's file. [Linux documents this risk](https://man7.org/linux/man-pages/man2/close.2.html)
even for a close interrupted by a signal. [Rust's `OwnedFd` implementation](https://doc.rust-lang.org/src/std/os/fd/owned.rs.html#201-227)
explains why it avoids a blanket retry across systems.
[`nix::unistd::close` in 0.30.1](https://docs.rs/nix/0.30.1/src/nix/unistd.rs.html#1346-1349)
consumes an owned file passed to it and returns only the error on failure.

## Recommendation for Alunan

Use A for ordinary files. Define success narrowly. The caller gave up
this handle and the operating system reported no error. A caller that
needs durable output must request a separate sync before closing. Leave
any handling of interrupted closes to the platform implementation.
Use B only when the API can guarantee that the returned owner remains valid.

Test the distinction with a fake filesystem. Make a read fail, release
descriptor 7 during close, assign 7 to another file and report a close
error. Expect `FinishError.Both` and verify that the second file stays
open. Reject an attempt to use the original `file` in the error branch.
