# 0130. Let the root package select Rust's system allocator

Status: Accepted for the native prototype

## Question

Can a library make a WebSocket executable install a Rust heap by
enabling a Cargo feature? What happens when the Rust median function
runs out of memory?

```sh
rg -n 'allocator =|runtime =|Foreign<' examples/rust-median examples/websocket
rg -n 'try_reserve_exact|NO_SPACE|RustError.Code' examples/rust-median
rg -n 'allocation_paths|posix_memalign|rust.allocator' src/adr_0091_cargo_integration*
```

The [median package](../../examples/rust-median/alunan.toml) selects
the allocator and permits its stats dependency to use `alloc`. The
[WebSocket package](../../examples/websocket/alunan.toml) does neither.
A new allocating dependency would require a decision in the root
package. In the [stats library](../../examples/rust-median/stats/src/lib.rs),
a failed reservation returns code 2. Follow the [caller](../../examples/rust-median/src/main.alu)
to see the exit status.

## Decision

Keep the [per-edge ceiling](0090_rust_support/0091-cargo-integration.md#features-and-runtime-requirements)
and allocator selection separate. A library may permit Rust allocation
while the executable declines to provide it. The compiler cannot infer
the executable author's choice from a dependency's manifest.

```toml
[rust]
allocator = "system"

[rust.dependencies]
stats = { path = "stats", runtime = "alloc" }
```

Only the package that owns the selected root can supply the allocator.
Recheck its manifest even under `--locked`. The lock records dependency
requests. It grants no allocator authority. Omit the allocator by
default. Generate it only when the target units require it.

For each compiled library, compare its external dependency names and
hashes with the target toolchain's metadata for core, compiler builtins
and alloc, or with another compiled unit. The `needs_allocator` flag
alone misses crates that depend on alloc. Reject unknown inputs,
competing global allocators, allocation error handlers and panic
handlers. The [unit check](../../src/adr_0091_cargo_integration/bridge/units.rs)
runs before and after the bridge becomes a static library.

The [metadata reader](../../src/adr_0091_cargo_integration/metadata.rs)
retains a path from each Alunan dependency edge to each Rust unit it
reaches. One core ceiling rules out allocation in a shared unit.
Two independent libraries in one adapter can have different ceilings.
To trace a feature that changed a shared dependency, follow the paths
and unified feature lists in `alunan explain --host` or the refusal
diagnostic. A single import line cannot show that unification.

## Allocation and failure

The [provider](../../src/adr_0091_cargo_integration/bridge/allocator.rs)
implements Rust's global allocator on arm64 macOS and arm64 and
x86-64 Linux. It requests the larger of the Rust alignment and pointer
size from `posix_memalign`. It returns null on failure and releases
successful allocations through `free`. The [link check](../../src/adr_0071_host_environments/linked.rs)
admits these imports for the provider. Rust can return a reservation
error. An infallible allocation that runs out of space aborts.

The caller still needs [foreign execution](0090_rust_support/0090-foreign-interfaces.md#unreviewed-execution),
Abort and Stall. The allocator belongs to Rust. It cannot consume
an Alunan arena or release an Alunan buffer. Rust must finish using
the borrowed input before it returns. The [owner adapter](0132-rust-owners.md)
uses the same provider for boxes that live across calls. Its caller
needs separate allocation and release permissions.

## Checks

Run `cargo test --locked --test packages rust_alloc` for the
[package checks](../../tests/packages/rust.rs). Run
`cargo test --locked --bin alunan adr_0091_cargo_integration::tests`
for the [linked probes](../../src/adr_0091_cargo_integration/tests.rs).
One counts a single release, refuses the next allocation and checks
the returned error code. Another requires 128-byte alignment and
forces a boxed value to run out of memory. The child must abort.
