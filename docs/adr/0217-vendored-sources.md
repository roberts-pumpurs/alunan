# 0217. Pin vendored Alunan source in the package lock

Accepted for [packages](0068-packages.md).

## Question

Which version of `codec` supplies `current::value()`? Can an edit to
`base/src/inner/mod.alu` change the result of a locked run?

```sh
rg -n 'old::|current::|vendored = true|base::|inner/mod' tests/packages/vendored.rs
rg -n 'fn visit|fn resolve|vendored source changed' src/adr_0068_packages.rs
rg -n 'fn snapshot|fn collect' src/adr_0068_packages/source.rs
```

Follow `current` to `vendor/v2`. Its library calls `base::value()`.
Follow the `base` dependency to the reexport in `src/lib.alu`, then
follow `mod inner` to the definition. The lock records a digest for
each of these two packages. Changing either one stops the run.

## Decision

Opt in on a [path dependency](0068-packages.md). Check the source
directories and the resulting `alunan.lock` into the same checkout.

```toml
[dependencies]
old = { package = "codec", path = "vendor/v1", vendored = true }
current = { package = "codec", path = "vendor/v2", vendored = true }
```

Read each version from its own manifest. Keep the canonical directory
as the source identity. Aliases for the same directory share a library.
Two directories with identical contents still define distinct types.

Pin every Alunan dependency of a vendored package recursively. Reject
a directory reached as both editable and vendored, including a workspace
member. Other path dependencies stay editable under `--locked` and keep
their existing lock entries.

Resolve vendored paths relative to the declaring manifest. Keep every
step inside the workspace or standalone package root. Reject symlinks
along the path, at the manifest, or anywhere under `src`. Require regular
files and directories. Reject Rust dependencies, Rust runtime settings,
and verification jobs in vendored packages. The resolver fetches nothing,
runs no package commands, and grants no host capabilities.

For each vendored package, record `blake3` alongside its relative
`source` in the version 1 lock. Hash `alunan.toml` and every `.alu`
file under `src` in path component order. For each file, hash the
package-relative UTF-8 path and then the exact file bytes. Prefix
each field with its byte length as a little-endian 64-bit integer.
Exclude timestamps, absolute paths, and build outputs. The module
loader looks up names and reads text in the same snapshot.

On first resolution, review the vendored files and commit the lock.
Once the lock pins a directory, `check`, `build`, and `run` reject changes
to its digest or removal of its pin even without `--locked`. To upgrade,
put the new version in a new directory, change the dependency path,
and run `alunan check`. Review the lock change. Use `--locked` to reject
a missing lock or any graph change.

## Tradeoffs

A digest tells you which package changed. Use a source diff to find
the file. Reading all the sources costs memory, and an unused module
can break the pin. In return, the pin covers the same files for every
binary and target. The lock cannot authenticate the original copy or
protect against someone replacing both the source and the lock.
Registry selection and remote downloads remain separate decisions.

Run `cargo test --offline --test packages vendored` to exercise both
versions, move the checkout, and try edits and redirects.
