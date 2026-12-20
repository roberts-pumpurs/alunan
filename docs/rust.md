# Call Rust from Alunan

Use an existing Rust function without writing a C wrapper. The checksum example lends Rust a slice of bytes. Two Alunan callers make different promises about the same function.

## Run the example

Start at the repository root or the root of the extracted release. Install rustup first. The bridge uses stable Rust and a pinned nightly to check Rust source. Review dependencies before building them.

```sh
rustup toolchain install stable nightly-2026-11-25 --profile minimal
cd examples/rust-checksum
alunan check --locked
alunan run --locked --bin rust-checksum
alunan run --locked --bin reviewed
```

Both programs return status 0 on success. In [alunan.toml](../examples/rust-checksum/alunan.toml), the dependency name `checksums` selects the local crate `byte-sum` with its `digest` feature enabled.

```toml
[rust.dependencies]
checksums = { package = "byte-sum", path = "checksums", features = ["digest"] }
```

## Borrow bytes across the boundary

The [ordinary caller](../examples/rust-checksum/src/main.alu) makes the foreign call visible in its signature.

```alunan
use foreign rust::checksums::digest;

fn checksum(data: Bytes) -> u32 needs Foreign<rust::checksums>, Abort, Stall {
    digest(data)
}
```

The [Rust function](../examples/rust-checksum/checksums/src/lib.rs) receives a shared byte slice. The first call adds 1, 0 and 255 to get 256. After the last use of the loan, the caller changes 1 to 2 and gets 257. Move that write above the first call, while the slice is still in use, and the checker rejects it.

## Put a limit on the call

The [reviewed caller](../examples/rust-checksum/src/bin/reviewed.alu) has the same body. Its contract rules out specific behavior.

```alunan
use reviewed rust::checksums::digest;

fn checksum(data: Bytes) -> u32 forbids Wait, Suspend, Stall, Alloc, Panic, Abort, Raise {
    digest(data)
}
```

The compiler checks a [review record](../src/adr_0091_cargo_integration/bridge/admission.rs) tied to the source, compiler and build inputs. Changing the implementation can invalidate the review even when the signature and lockfile stay the same. Adding `reviewed` to an arbitrary import cannot supply that evidence.

Run `alunan explain --host --locked --bin reviewed` to inspect the generated adapters. See [the proof of slice reuse](lean.md#when-two-checksums-agree) for a bug that checking the return value alone would miss.

## Own a Rust value

The [owner example](../examples/rust-owner/src/main.alu) creates a checksum, lends it to a mutating call, then transfers ownership.

```alunan
let mut state = start(input)?;
discard update(&mut state, tail);
finish(move state)
```

The borrow ends before the move. Even an error from `finish` consumes the owner. In the same file, `preview` instead schedules `defer state.release();` so Rust drops the first value even if acquiring a second one fails.

For more examples, follow [a callback that stops a Rust scan](../examples/rust-checksum/README.md#stop-a-rust-scan-from-alunan), [partial writes on error](../examples/rust-hex/README.md) or [a streaming regex search](../examples/search-regex/README.md).
