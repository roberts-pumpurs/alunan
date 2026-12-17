# 0232. Grant native entropy to one Rust std crate

Accepted for arm64 macOS and arm64 and x86-64 Linux.

## Question

Why does counting repeated words need random bytes when the
[command](../../examples/rust-hashmap/src/main.alu) never calls
`Entropy.fill`?

```sh
rg -n 'native-entropy|runtime|Foreign<|peak_frequency|HashMap' examples/rust-hashmap
rg -n 'native_entropy|check_imports|libraries.roots' src/adr_0091_cargo_integration*
rg -n 'CCRandomGenerateBytes|getrandom|poll' src/adr_0071_host_environments/linked.rs
(cd examples/rust-hashmap && ../../target/debug/alunan explain --host --locked)
```

Follow `peak_frequency` into [counts](../../examples/rust-hashmap/counts/src/lib.rs).
`HashMap::new()` uses Rust's default hasher. Rust seeds it with
random keys. Neither the function signature nor the Cargo graph
shows how the target supplies those keys.

## Evidence

The [map](../../examples/rust-hashmap) and [set](../../examples/rust-std)
executables differ in these imports with `nightly-2026-11-25`.
Build each command with `alunan build --locked --target TARGET -o OUTPUT`.
Compare the undefined symbols with `llvm-nm -ju` on Mach-O and
`llvm-nm -Dju` on ELF.

| Target | Imports added by the map |
| --- | --- |
| arm64 macOS | `_CCRandomGenerateBytes`, `_memset` |
| arm64 Linux | `getrandom@GLIBC_2.25`, `poll@GLIBC_2.17` |
| x86-64 Linux | `getrandom@GLIBC_2.25`, `poll@GLIBC_2.2.5` |

The core profile already permits `memset`. Both Linux images dropped
`memcmp`. Linux host adapters for `Entropy.fill` and
`Stdout.writeWhenReady` can supply both new imports. Before this
change, adding those calls let the Linux build pass without a Rust
entropy grant.

## Decision

The executable root names the Rust dependency with
`native-entropy = "counts"` under `[rust]`. The [std requirements](0179-native-rust-std.md)
still apply. Select the system allocator, set `native-std = true`
and permit std on the dependency. Recheck the grant under
`--locked`. The lock records dependency selection. The manifest grants
authority.

For a Rust library with Cargo dependencies, see the separate
[graph grant](0251-rust-entropy-graph.md). The following limits apply
to the direct grant.

A linked image cannot attribute a shared symbol to one Cargo crate.
The root must declare the only Rust dependency. Cargo must select a
single user library, and its compiler metadata must show it uses std. This excludes
commands that combine the map with another crate, even a reviewed
checksum. A library cannot grant this access to its caller.

For every std bridge, link a temporary executable that references all
imported Rust entries without Alunan host adapters. Never run it.
Check its dynamic imports during `check`, `build`, `run` and
`explain --host`. This costs an extra link and requires the target
linker during checking. An unused Rust import can fail this check.
Check the final executable again before installation.

The grant admits `CCRandomGenerateBytes` on macOS and `getrandom` on
Linux. It admits `poll` on Linux only alongside `getrandom`. The check
covers symbol names. It cannot prove which function uses them, constrain
their arguments or detect direct system calls. Foreign Rust retains
ambient process authority. The grant does not establish a sandbox.

## Checks

Run `cargo test --locked --test packages rust::` and
`sh tests/rust-std.sh`. The [package tests](../../tests/packages/rust.rs)
remove the grant under lock and check that the old executable survives.
The [target script](../../tests/rust-std.sh) builds offline and checks
the denial even when the host uses both Linux imports. It also checks
that the grant cannot authorize `poll` alone.
