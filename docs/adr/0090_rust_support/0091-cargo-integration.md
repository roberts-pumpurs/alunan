# 0091. Resolve Rust dependencies with Cargo

Status: Proposed

Scope: [Compiler and tooling](../README.md#compiler-and-tooling)

## Context

Which crate supplies `rust::checksums::hash`? Can adding a dependency
to the simulator enable Rust's standard library in the firmware?

```sh
rg -n 'rust::checksums|rust.dependencies|runtime =' docs/adr/0090_rust_support
rg -n 'firmware|simulation|locked' docs/adr/0068-packages.md
```

Follow the import to its package manifest, then follow the local alias
to the selected package and version in the lockfile. Inspect the
target's resolved features and linked runtime requirements. A manifest
shows one request. Another dependency in the same program can change
the result.

## Decision

Let Alunan select [program roots and Alunan packages](../0068-packages.md).
Let Cargo select Rust packages and resolve their features. Generate
one Cargo project for each selected Alunan root that needs Rust.
Build all Rust adapters for that root together. A program with no
Rust dependencies needs no Cargo installation.

### Declare the dependency

Use a separate table in `alunan.toml`. This keeps `[dependencies]`
available for ordinary Alunan packages, including one named `rust`.

```toml
[package]
name = "frame-check"
version = "0.1.0"

[rust.dependencies]
checksums = { package = "crc32fast", version = "1.5", default-features = false }
```

```text
use foreign rust::checksums::hash;

fn checksum(data: Bytes) -> u32
    needs Foreign<rust::checksums>, Abort, Stall {
    hash(data)
}
```

Here `checksums` is the application's local name for `crc32fast`.
The example requests a real crate to illustrate resolution. It does
not certify that a particular release satisfies the build policy,
runtime limits or a reviewed contract. Change the import to
`use reviewed` only with the [matching admission](0090-foreign-interfaces.md).
The manifest alone selects neither trust mode.

| Field | Rule for the first implementation |
| --- | --- |
| Local key | Use a valid Alunan identifier. Each package sees only its directly declared Rust dependencies. |
| `package` | Default to the key. Use the actual Cargo package name here, including any hyphens. |
| `version` | Use a Cargo version requirement against crates.io. A string entry abbreviates this field. |
| `path` | Alternative to `version`. Resolve relative to the declaring manifest and require a matching Cargo package with a library target. |
| `features` | List Cargo features requested on this edge. Default to an empty list. |
| `default-features` | Default to false in Alunan. Always emit the Boolean explicitly in Cargo's manifest. |
| `runtime` | Alunan-only ceiling for the target dependency and its closure. Accept `core`, `alloc` or `std`. Default to `core`. |

Require exactly one source selector. Reject unknown keys, Git sources,
alternate registries, patches and binary-only dependencies in the first
version. Report the offending manifest entry. Apply Cargo's own
[version and package renaming rules](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html).
For example, `"1.5"` permits compatible releases. The lockfile records
the exact selection.

Resolve the leading `rust::` in a foreign or reviewed import against
this table. Ordinary [module imports](../0067-modules.md) keep their
existing meaning. Reject an undeclared transitive crate even if Cargo
has downloaded it. A standalone file has no implicit manifest. Point
the author to the package command when a file needs a dependency.

### Resolve one program at a time

1. Select the Alunan root and its library dependencies. Collect their
   declared Rust edges, including edges required by private helpers.
   Do not add edges from unrelated workspace members.
2. Generate an isolated Cargo workspace under the build directory.
   Use an explicit resolver version of `"2"` for this first format.
   Give each declaring Alunan package a generated Rust adapter crate.
   The bridge root depends on those adapters. Keep their dependency
   names local so two packages can both use `checksums` for different
   versions. Use deterministic internal names and a source map back
   to manifest entries. Never edit a dependency's manifest.
3. Resolve with [Cargo metadata](https://doc.rust-lang.org/cargo/commands/cargo-metadata.html)
   using `--format-version 1`. Parse the supported schema, follow
   resolved edges and treat Cargo's package IDs as opaque identifiers.
   Preserve package source, name, version and library target. Use the
   resolved edge to connect the local name to the crate Cargo compiles.
4. Select the Rust target corresponding to the
   [Alunan target](../0069-compilation-targets.md). Use target-filtered
   metadata to inspect dependencies. Check actual compilation units
   against the selected graph. Use [generated bindings](0092-binding-generation.md) for the actual calls.
   The metadata graph alone cannot certify
   the final runtime or precise compiler options.
5. Check every Rust import in the selected crates against those inputs.
   Compile generated calls with the same package selections, features,
   target and relevant compiler options used for the final bridge.
   Link one Rust bridge artifact into each native executable.

Treat each selected library as a root when checking it independently.
Recheck its assumptions in each consuming program. A library compiled
alone can see fewer features than the same library in an application.
A workspace command processes each root separately. This can duplicate
resolution work and select different compatible versions across
binaries. It keeps a firmware build independent of simulator selection.

### Features and runtime requirements

Cargo [combines feature requests](https://doc.rust-lang.org/cargo/reference/features.html#feature-unification)
for a shared dependency subject to the selected
[resolver](https://doc.rust-lang.org/cargo/reference/resolver.html).
Disabling defaults on one edge cannot cancel a request on another.
Two aliases do not guarantee two compiled instances. Let Cargo report
incompatible constraints. Do not retry with a different feature set.

Apply the [core default](../0070-core-by-default.md) to Rust as well.
A package author opts into Rust allocation or std explicitly.

```toml
[rust.dependencies]
codec = { path = "../codec", features = ["tables"], runtime = "alloc" }
```

`runtime` states what the edge permits. It does not enable any Cargo
feature, install an allocator, supply an OS service or grant permission
to execute foreign code. A Rust dependency using only core can fit all
three ceilings. Allocation requires a compatible allocator and failure
policy. Rust std requires explicit permission and a compatible target
runtime. Verify panic handling and native link requirements separately.

Check each edge after unification. If two paths reach one instance
and that instance requires std, a core-only edge fails even when the
other edge allows std. Show both dependency paths and the feature
that introduced the requirement when known. A feature named `std`
is a clue. Establish actual requirements from toolchain evidence for
the compiled target units and their dependencies. Reject an unknown
requirement under a ceiling the toolchain cannot prove. Inspect the
final link for undeclared runtime inputs. Host tools using std do not
by themselves require target std.

A core-compatible crate can still require an unreviewed call. A
freestanding environment that rejects ambient execution must reject
that call under [ADR 0090](0090-foreign-interfaces.md#unreviewed-execution).

### One committed lockfile

Extend [alunan.lock](../0068-packages.md#dependency-resolution-and-identity)
with a versioned Rust section keyed by stable Alunan root identity.
Store the normalized manifest inputs, resolver and adapter format,
alias-to-package edges and a lossless copy of Cargo's lockfile for
each generated workspace. Keep local paths relative to their declaring
source. Generate stable workspace names independent of checkout paths.
The user's checkout has one authoritative lockfile. Private Cargo.lock
files in the build directory can be regenerated.

Restore the recorded Cargo.lock before resolution. On an ordinary
command let Cargo update it when required. Reuse locked versions
that still satisfy the manifest. Publish successful changes to the
selected root entries atomically, preserving other roots. Serialize
concurrent updates and recheck the inputs before publication. A failed
resolution leaves the previous file intact. Never use an imported
library's own Cargo.lock as the application's selection.

With `--locked`, require a matching root entry and pass `--locked` to
Cargo. Reject a changed edge or feature request even when Cargo could
reuse its lockfile bytes. Do not rewrite either committed selections
or the user's manifests. [Cargo's frozen mode](https://doc.rust-lang.org/cargo/commands/cargo-build.html#manifest-options)
also prohibits network access. Locked builds can still fetch missing
locked sources. Use frozen resolution for the offline acceptance test.

Keep the version solution independent of the target. Derive target
units and enabled features for each build. A lockfile records no
permission to execute code. A path edit can preserve every locked
edge while invalidating a review.

### What Cargo may execute

Use a toolchain-controlled invocation directory and configuration.
Do not inherit project overrides that can substitute a compiler,
wrapper, linker or source behind the recorded plan. Identify the
selected toolchain and configuration in the report.

Before any command that can run dependency code, inspect the resolved
graph for build scripts and procedural macros, including transitive
ones. Reject them in the first implementation. If the toolchain
cannot establish that a candidate is inactive, reject it with its
dependency path. Do not run a build or rustdoc to find out whether
running it was allowed. Neither import mode grants build-time access.
Apply the [build execution rules](0098-build-execution.md) even when
the selected Rust operation has a runtime review.

### Commands, identity and diagnostics

| Command | Required outcome |
| --- | --- |
| `alunan check` | Resolve, validate build policy, type-check the bridge and verify the import contracts. Report any final link checks that still require an image. |
| `alunan build` | Apply the same checks, compile the bridge for the selected target and verify its link inputs. |
| `alunan run` | Require the checked executable and compatible runner. Never replace a missing bridge with a host-native build. |

Resolve `Foreign<D>` and reviewed imports against the actual target
instance. For [cache reuse](../0038-cache-lifetime.md) and review,
include the selected source contents, resolved dependency graph,
enabled features, host and target identities, toolchain versions,
panic strategy, profile, relevant flags, adapter and contract identities.
An alias change alone does not create a new Rust package identity.
A changed instance must recheck every dependent call and review.

Extend the [host report](../0071-host-environments.md#explaining-a-build)
with the Alunan root, manifest edge, resolved Rust library and version,
effective features, runtime evidence and the reason for any refusal.
Keep generated files inspectable. Point the first diagnostic at the
user's manifest or import and retain the underlying Cargo diagnostic.

## Resolution experiment

I used Cargo 1.96.1 with four temporary local packages and resolver 2.
The bridge depended on `left`, which disabled defaults on `digest`.
The default feature of `digest` enabled an empty feature named `std`.
The fixture also had a build script that would panic if executed.

```sh
cargo metadata --offline --format-version 1
cargo tree --frozen -f '{p} [{f}]'
```

The first tree showed no features on `digest`. I added `right` to the
bridge. It depended on the same `digest` with defaults enabled.
`cargo metadata --frozen --format-version 1` exited 101 because the
lockfile needed an update. After repeating the two commands above,
both paths showed `default,std`. Neither command ran the failing
script. This tests Cargo's behavior for this fixture. It establishes
neither actual use of Rust std nor general build isolation.

## Checks for the prototype

1. Build an Alunan-only command without Cargo installed. Add a Rust
   import without a manifest edge and diagnose it at the import.
2. Resolve a renamed crate and two incompatible major versions.
   Preserve distinct identities. Reject an effect for the wrong one.
3. Repeat the feature experiment with a dependency that requires std.
   Reject the core-only path. Move the second edge to an independent
   simulator package and verify identical firmware features alone
   and under `--workspace`.
4. Delete the build directory and restore a locked build from cached
   sources offline. Change only a feature request. Require a locked
   failure even if Cargo.lock would be unchanged.
5. Change a path dependency's function body. Keep its version fixed.
   Reject a stale reviewed import on a warm build and a clean build.
6. Add a transitive build script and then a procedural macro. Check
   that each fails before any observable package action under check,
   build and run. Report the path to the offending package.
7. Compare a core-only target image with a hosted build. Verify the
   target runtime requirements independently of the tools on the host.

## Prototype evidence

Run `cargo test --locked --test packages rust::`. The
[fixtures](../../../tests/packages/rust.rs) create local Rust crates.
Two Alunan packages use the same alias for versions 1 and 2 of
`my-checksum`. The library target is named `digest`. Selecting another
root enables defaults there and leaves the first program's features
unchanged.

The [resolver](../../../src/adr_0091_cargo_integration.rs) runs
before source checking for each selected package root. It locates
Cargo and rustc with `rustup which --toolchain stable`. It invokes
Cargo outside the checkout with a private Cargo home under
`~/.cache/alunan/cargo-v1`. Set `CARGO_NET_OFFLINE=true` to require
cached sources. Roots with no Rust edges skip this step.

The [lock writer](../../../src/adr_0068_packages.rs) serializes
updates on the workspace directory. Each selected entry contains
relative requests, resolved library names, and the original Cargo.lock
text. The tests move a checkout, delete its build directory, rebuild
offline, and change a feature under `--locked`. Two concurrent
commands select different binaries and leave both selections usable.

Run `alunan explain --host` on a binary to find the generated
manifests under `target/rust`, the target's active features and each
edge's declared ceiling. The next invocation regenerates its inputs
from the manifests and committed lock. The generated copy carries
no authority.

A standalone Rust import or an alias visible only through a dependency
fails at the import. Direct imports trigger [binding generation](0092-binding-generation.md#prototype-evidence).
The pinned toolchain must reproduce the selected graph and Cargo.lock.
The compiler checks the generated adapter and its runtime dependencies
in a fresh workspace. A final executable still needs a link check.

The [median example](../../../examples/rust-median/README.md) uses
`runtime = "alloc"` on the stats edge. Only the root package can
[select the system allocator](../0130-rust-system-allocator.md).
The [tests](../../../tests/packages/rust.rs) select one crate through
two packages, enable a feature through one path and reject allocation
under the other path's core ceiling.
