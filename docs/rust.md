# Call Rust from Alunan

```alunan
use foreign rust::checksums::digest;

fn checksum(data: Bytes) -> u32 needs Foreign<rust::checksums>, Abort, Stall {
    digest(data)
}
```

The [Alunan caller](../examples/rust-checksum/src/main.alu) lends a slice to [Rust](../examples/rust-checksum/checksums/src/lib.rs). Rust adds the bytes and returns a `u32`.

## Run the example

Start at the repository root or the extracted release root with rustup installed. Review the dependency before building it.

```sh
rustup toolchain install stable nightly-2026-11-25 --profile minimal
cd examples/rust-checksum
alunan check --locked
alunan run --locked --bin rust-checksum
alunan run --locked --bin reviewed
```

Both commands exit 0 without printing. The name `checksums` comes from [alunan.toml](../examples/rust-checksum/alunan.toml).

```toml
[rust.dependencies]
checksums = { package = "byte-sum", path = "checksums", features = ["digest"] }
```

## Borrow bytes across the boundary

```alunan
let mut bytes = [0u8; 5];
bytes[1] = 1u8;
bytes[3] = 255u8;
let data = &bytes[1..4];
if checksum(data) != 256u32 { return 1; }
bytes[1] = 2u8;
if checksum(&bytes[1..4]) != 257u32 { return 2; }
```

The first slice holds 1, 0 and 255. Move `bytes[1] = 2u8;` just above the first call. The checker rejects the write because Rust still needs the borrowed bytes.

## Put a limit on the call

```alunan
use reviewed rust::checksums::digest;

fn checksum(data: Bytes) -> u32 forbids Wait, Suspend, Stall, Alloc, Panic, Abort, Raise {
    digest(data)
}
```

The [reviewed caller](../examples/rust-checksum/src/bin/reviewed.alu) forbids allocation and waiting. The compiler checks a [review record](../src/adr_0091_cargo_integration/bridge/admission.rs) against the source, compiler and build inputs. An implementation edit can invalidate that record even with the same signature and lockfile.

Run `alunan explain --host --locked --bin reviewed` to locate the generated adapters. [Check slice reuse in Lean](lean.md#when-two-checksums-agree).

## Own a Rust value

```alunan
use core::rust::RustError;
use foreign rust::digest::{start, current, update, finish, fresh, drops};

fn sum(input: Bytes, tail: Bytes) -> Result<u32, RustError>
    needs Foreign<rust::digest>, Alloc<rust::system>, Free<rust::system>, Abort, Stall {
    let mut state = start(input)?;
    discard update(&mut state, tail);
    finish(move state)
}
```

In [rust-owner](../examples/rust-owner/src/main.alu), `update` borrows the checksum. `finish` consumes it even on error. The signature names both allocation and release through Rust's system allocator.

Try [stopping a Rust scan with a callback](../examples/rust-checksum/README.md#stop-a-rust-scan-from-alunan), [partial writes](../examples/rust-hex/README.md) or [a streaming regex search](../examples/search-regex/README.md).
