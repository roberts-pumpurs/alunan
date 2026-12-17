# 0267. Restrict compile-time environment reads in local Rust libraries

Accepted for arm64 macOS and arm64 and x86-64 Linux.

## Question

Can moving the [duplicate key check](../../examples/rust-json-keys/src/main.alu)
change its result under the same entropy grant?

```sh
rg -n 'native-entropy|duplicate_keys|duplicates \+=' examples/rust-json-keys
rg -n 'ALUNAN_TEST_PATTERN|MANIFEST_DIR|CARGO_PKG_' tests/packages/rust.rs
rg -n 'env_clear|local_inputs|env-dep:|check_entropy_graph' src/adr_0091_cargo_integration
```

Follow `duplicate_keys` into [keys](../../examples/rust-json-keys/keys/src/lib.rs).
In a copy, we made the increment depend on `option_env!("ALUNAN_TEST_PATTERN")`
and `env!("CARGO_MANIFEST_DIR")`. We reviewed the changed source once.
The [bridge](../../src/adr_0091_cargo_integration/workspace.rs) clears the
caller's environment. Setting the test variable to `^ERROR `, setting it
to `^WARN ` and unsetting it all gave exit code 0.

Cargo then supplies the absolute manifest directory. Our copy doubled
the increment when that path ended in `/moved checkout/keys`. After
the move, `check --locked` and `build --locked` still passed. The program
exited with code 1. The source, grant and lockfile stayed the same.

## Decision

For each local library under a [graph grant](0251-rust-entropy-graph.md),
check the pinned rustc's `# env-dep:` records alongside the
[local files](0258-rust-entropy-sources.md) in both compilations.
[The graph](../../src/adr_0091_cargo_integration/metadata.rs) already pins
the library target, package name and version. Allow `CARGO_CRATE_NAME`,
`CARGO_PKG_NAME`, `CARGO_PKG_VERSION` and its `MAJOR`, `MINOR`, `PATCH`
and `PRE` components. Other Cargo metadata can come from outside the
reviewed files, for example a description inherited from a workspace.

[The bridge](../../src/adr_0091_cargo_integration/bridge/units.rs) rejects
every other recorded name, even when `option_env!` returned `None`.
A later build could supply a value. The diagnostic names the input and
omits its value. Put a fixed pattern in a reviewed file. No environment
value enters the grant or the source report.

A search for `env!` misses the test's macro alias and a search for
`CARGO_MANIFEST_DIR` misses its `concat!` expression. Follow the alias
to see how the program uses the input. The compiler records the expanded
name. This rule covers only the environment reads rustc records for
local libraries. Registry packages, direct grants and runtime access
keep their existing rules.

Run `cargo test --locked --test packages rust::rust_entropy_graph` and
`sh tests/rust-std.sh`.
