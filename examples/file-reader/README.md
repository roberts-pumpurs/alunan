# Read a whole file into a buffer

Add `file_reader` to a sibling application's `alunan.toml`.

```toml
[dependencies]
file_reader = { path = "../file-reader" }
```

Import `use file_reader::readFile;`. Run `alunan check` in the application
and commit its updated `alunan.lock`. Keep the relative path between
the packages when you move them.

## Grant read access

[readFile](src/lib.alu) borrows a directory `&ReadDir<S>` and an allocator
`&mut Allocator<A>`. The caller needs `FsOpenRead<S>`, `FsRead<S>`,
`FsClose<S>`, `Alloc<A>`, `Free<A>` and `Stall`.

For example, if `input` has type `&ReadDir<Config>` and the `Config`
path policy allows `b"config.toml"`, call
`readFile(input, b"config.toml", alloc)`. Grant the application access
to the [managed directory](../../docs/adr/0120-managed-directories.md)
that contains the file.

```sh
ALUNAN_DIR_READ_Config=managed:/srv/config ./app
```

The native targets `aarch64-apple-darwin`, `aarch64-unknown-linux-gnu`
and `x86_64-unknown-linux-gnu` support this grant. The WASI and
`thumbv6m-none-eabi` targets lack the `FsOpenRead` binding.

## Handle the result

After a successful open, `readFile` reads until EOF and closes the file
once, even if the read fails. Never retry the close.

* `Ok(data)` and `Err(FinishError.Cleanup(data, close))` both give you
  the complete `Buffer<A>`. In the second case, the close failed.
  Read the bytes with `data.bytes()`. Free the buffer in both cases
  with `Buffer.free(move data, alloc)`.
* `Err(FinishError.Work(work))` reports a `ReadError`, `OutOfMemory`
  or `Overflow`. The reader frees the partial buffer.
  `Err(FinishError.Both(work, close))` also reports the close error.
* `Err(_: OpenError)` means the open failed.

## Verify

Run these commands from the repository root.

```sh
(cd examples/file-reader && alunan check --locked)
python3 -B examples/file-reader/verify.py "$(command -v alunan)"
```
