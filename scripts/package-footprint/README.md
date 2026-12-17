# What does a locked Base64 dependency add to a macOS executable?

Declaring Base64 left the executable byte-identical to core in all five
rounds. Calling the encoder added 260 bytes of code and 128 bytes to
the file. Neither size varied across rounds.

Run on arm64 macOS with Python 3.11 or later, Xcode and a release compiler.

```sh
ALUNAN=/absolute/compiler python3 -B scripts/package-footprint/run.py
```

[The run](results.txt) records five rounds at source revision
`ef229816697335c0f5ce4f30ea3ec7bd68f55baa`. Each round builds these
cases in order, once per case. Each build starts in a new directory with
private home, temporary and cache directories.

| Case | Source | Manifest and lock |
| --- | --- | --- |
| core | [Compare two arguments](core/src/main.alu) | [No dependencies](core/alunan.lock) |
| unused | [Compare two arguments](core/src/main.alu) | [Pin Base64](base64/alunan.lock) |
| used | [Encode the first argument and compare the result with the second](base64/src/main.alu) | [Pin Base64](base64/alunan.lock) |

The runner copies the [library](../../examples/base64) into `vendor/base64`
for both locked dependency cases. The core case has no vendor directory
or index. After the first unused build, the runner uses the
[local index](../package-index/index.py) to publish the library in a
private directory and review it against the vendored files and lock.
Raw bytes count the manifest and `src/**/*.alu`. The archive count covers
the version 1 JSON file alone. Neither count includes tests, the caller,
the lock or the receipt.

## What the runner checks

The runner uses these commands in each staged application.

```sh
"$ALUNAN" build --locked --target aarch64-apple-darwin --trace -o probe
"$ALUNAN" explain --host --locked --target aarch64-apple-darwin
file probe
otool -L probe
nm -uj probe
size -m probe
```

The [Darwin builder](../../src/adr_0040_compiler_distribution.rs) feeds C to
Clang with `-isysroot <macOS SDK> -std=c11 -O2 -x c - -o probe`. The runner
rejects native executable reuse. It runs each binary with `foo foo` and
`foo Zm9v`. The core and unused cases return 0 then 1. The used case
returns 1 then 0. The runner also checks same-length mismatches, padding
and overflow of the caller's 64-byte buffer.

All host plans borrow only the arguments. None requests a service or
selects a provider or binding. All three binaries link only
`/usr/lib/libSystem.B.dylib`. Their direct imports contain no filesystem,
network or allocator calls. This check says nothing about internal work
by the loader or libSystem.

* Core and unused import only `_strlen`. The [backend](../../src/adr_0039_native_backend/mod.rs)
  lowers argument indexing to [`argument`](../../src/adr_0039_native_backend/runtime.c),
  which calls `strlen` on each requested argument.
* Used also imports `___stack_chk_guard` and `___stack_chk_fail`.
  The backend emits a local `uint8_t storage_v5[64]` for the caller's buffer.
  Clang checks the stack guard on return. Inspect `alunan dump-c --locked`
  and `otool -tvV probe` in the staged application to trace those calls.

## Why the file and code deltas differ

Code bytes count only `__TEXT,__text`. File bytes include padding, data,
stubs, link metadata and the signature. In these builds, `otool -l probe`
shows that both `__TEXT` and `__DATA_CONST` occupy 16,384 file bytes each
in every case. The extra 260 code bytes fit within `__TEXT`.
The file grows by 128 bytes because `__LINKEDIT` grows from 664 to 792 bytes.
This measures the encoder together with its caller, buffer and error path
on this toolchain. It does not isolate a cost per library function or
measure runtime memory.
