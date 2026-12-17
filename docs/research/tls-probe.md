# Where Alunan rejects rustls with ring

`alunan check --locked` rejects rustls 0.23.46 at its own build script.
Cargo resolves ring 0.17.14, but Alunan stops walking that path at rustls.
A second check requests ring directly and rejects ring's build script.

Both commands exited 2 with empty stdout. These are the complete stderr
lines after removing each temporary package directory prefix.

```text
src/main.alu: ./alunan.toml: rust.dependencies.rustls -> rustls 0.23.46 [ring,std]: Rust build script is not admitted
src/main.alu: ./alunan.toml: rust.dependencies.ring -> ring 0.17.14 [alloc,default,dev_urandom_fallback]: Rust build script is not admitted
```

## Reproduce offline

Set `ALUNAN` to the path of a prebuilt executable. Run the [probe](tls-probe.sh)
from the checkout root.

```sh
docs/research/tls-probe.sh "$ALUNAN"
```

The recorded run used target `aarch64-apple-darwin`, Cargo 1.99.1,
and Alunan base `6293d52da51f4b54ffe0a628f59f85e932c528e6`.
The executable's SHA-256 was
`35824148b7d4453fc58536fa6bdd875a583648bb2dbfc66e3d2cc1af17f5da7a`.

Use Python 3.9 or later, rustup with stable installed, and a populated
crates.io sparse cache in `$CARGO_HOME` or `~/.cargo`. The script's
`graph` table lists the required archives by name and version.
The index must also contain the entries in `inactive`. Cargo reads
configuration above its working directory, so the probe refuses a checkout
with Cargo configuration in the root or any parent directory.

The probe copies only index entries, registry configuration, and crate
archives into a temporary home in the checkout. It exposes only installed
stable toolchains. Alunan creates its own temporary working directory
under `/tmp` in [Tools::new](../../src/adr_0091_cargo_integration/workspace.rs).
The probe installs nothing and runs no foreign build scripts.

## What the checks cover

The probe recreates Alunan's resolver 2 bridge and adapter manifests.
It runs `cargo generate-lockfile --offline` there and checks the full
lock against a pinned SHA-256 before running `cargo metadata --frozen`.
The script compares the active versions, features, dependency edges, and
`custom-build` targets against the recorded graph. The output marks
build dependencies with `+` and empty fields with `-`.

| Direct request | Registry packages in Cargo.lock | Active on arm64 macOS | Active packages with build scripts |
| --- | ---: | ---: | --- |
| rustls without defaults, with `ring`, `std` | 25 | 14 | rustls, ring, libc |
| ring with defaults | 19 | 8 | ring, libc |

Adding `tls12` in a separate run changed the diagnostic to
`[ring,std,tls12]` and left the Cargo.lock digest unchanged. This is
why the probe checks the active features separately.

Both rustls and rustls-webpki 0.103.17 select the same ring package.
The direct ring probe matches its unified features. Cargo locks
`wasi` 0.11.1+wasi-snapshot-preview1, `windows-sys` 0.52.0,
`windows-targets` 0.52.6 and its eight architecture packages even
though the selected target uses none of them.

For each request, the probe supplies an `alunan.lock` with that Cargo
lock and a minimal program with no foreign calls. It runs
`alunan check --locked --target aarch64-apple-darwin` offline.
The probe succeeds only if both commands produce the exact refusals
above and leave their locks unchanged.

[resolve](../../src/adr_0091_cargo_integration.rs) accepts the locked
requests and obtains Cargo metadata before it calls
[Metadata::libraries](../../src/adr_0091_cargo_integration/metadata.rs).
There, `Package::library` rejects any `custom-build` target. The walk
records the refusal and skips that package's dependencies. Neither
check reaches libc, final selection comparison, binding generation,
bridge compilation, linking, native import checks, or a TLS handshake.

In the cached sources, rustls's `build.rs` has an empty `main` when
`read_buf` is off, as it is here. Admission checks the target kind
without inspecting that body. In ring's `build.rs`, `build_library`
uses `cc` to build native code and requests static linking. Whether those
native inputs pass later checks remains untested.
