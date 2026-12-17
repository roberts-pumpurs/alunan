# 0098. Separate Rust build execution from target runtime requirements

Status: Proposed

Scope: [Platform requirements](../README.md#platform-requirements)

## Context

Can `alunan check` execute code supplied by a Rust dependency? Does
a successful optimized checksum prove that the debug image can link
without Rust std?

```sh
rg -n 'build script|procedural macro|runtime' docs/adr/0090_rust_support/0091-*.md
rg -n 'personality|optimized' docs/adr/0090_rust_support/0092-*.md
```

Follow the selected dependency graph to the host tools and target
units separately. A reviewer must inspect both the build inputs and
the final link. Neither the lockfile nor a crate's feature spelling
settles these questions.

## Decision

Use the [provider admission model](../0074-trusted-declarations.md)
for tools that can execute package code during a build. Keep those
admissions distinct from the runtime import and from the target's
[core, alloc or std ceiling](0091-cargo-integration.md#features-and-runtime-requirements).
The first toolchain admits no dependency build scripts or procedural
macros. Ordinary Rust libraries remain usable when their graph meets
the rest of the contract.

### Before discovery

1. Resolve manifests and acquire sources under the selected toolchain's
   controlled Cargo configuration. Record the package graph, compiler
   and tool locations, target and inputs. Treat metadata as input
   data. Do not execute package-provided discovery helpers.
2. Identify active host executables, procedural macro libraries, native
   generators and compiler or linker substitutions. Include transitive
   build dependencies. Reject an unknown executable step before
   invoking any command that could run it. Do this before generating
   rustdoc JSON as well as before ordinary compilation.
3. Match each permitted step to the reviewed host configuration and
   exact input identity. A successful runtime review of a function
   cannot authorize a build step. A crate cannot grant itself access
   by adding a manifest key.
4. Keep host outputs separate from target artifacts. Verify generated
   sources, native objects, link directives and conditional compilation
   inputs before using them. Rerun admission when these change.

[Cargo build scripts](https://doc.rust-lang.org/cargo/reference/build-scripts.html)
can emit compiler and linker instructions. [Procedural macros](https://doc.rust-lang.org/reference/procedural-macros.html)
run during compilation. A future admitted step must specify its host
executable, inputs, writable outputs, environment, tool dependencies
and permitted external access. Reject it when the host cannot enforce
the declared limits. A fresh output directory prevents reuse of stale
files. It provides no isolation by itself.

This policy costs compatibility with crates that depend on generators
or derive macros. Keep the refusal actionable. Name the first blocked
step, its dependency chain and the feature that selected it when
available. Do not silently disable the feature or skip checking the
affected imports.

### Evidence for target runtime requirements

Require a target provider to describe how it observes the Rust compiler
units and native link inputs. A supported Rust toolchain must supply
a complete record for the selected target and profile. Match each
unit to its resolved package, effective features, compiler options,
dependency artifacts and runtime libraries. Include the generated
bridge, panic handler, allocator, compiler support routines and native
objects. Reject an unclassified input when it could violate the
declared runtime ceiling.

| Stage | Required evidence | Failure |
| --- | --- | --- |
| Resolution | Selected package edges and requested ceilings | An edge requests a runtime unavailable on this target. |
| Source check | Target unit dependencies, effective runtime requirements and provider evidence for required hooks | A core-only unit depends on alloc or std, or the toolchain cannot classify a required input. |
| Final link | Actual target link inputs, symbols and support libraries for this build profile | Missing hook, duplicate runtime, unresolved symbol or undeclared runtime dependency. |
| Run | Matching checked artifact and compatible launcher | A stale artifact or unavailable runtime cannot run. |

For a shared unit apply the strictest ceiling of all incoming paths
that include it. Check generated bridge overhead against the operation
that needs it. A hosted executable may use std elsewhere while a
core-only adapter uses only core. Preserve that distinction through
unit attribution. If combined code generation hides the attribution,
require a pre-link dependency record that establishes it or refuse
the stronger claim.

Do not infer core compatibility from `#![no_std]`, disabled default
features, a successful release build or the absence of a familiar
symbol. A profile can remove unused code. Require the selected target's
panic and allocator arrangement to be consistent across all adapters.
A core-only call may still terminate through an explicitly admitted
abort implementation. Reject a missing runtime symbol instead of
linking an undeclared library or inventing a replacement definition.

### Cache and diagnostics

Include the evidence in the [build identity](../0038-cache-lifetime.md).
Separate host and target fingerprints. Record the controls used for
build execution and the resolved target requirements in the
[host report](../0071-host-environments.md#explaining-a-build).
A cached build cannot inherit an expired admission. A check that
requires no final image must state which link evidence remains pending.

## Checks for the prototype

* Add a transitive generator with an observable action. Run check,
  build, run and interface discovery. Require refusal before the action
  even when an exact runtime review exists.
* Select that generator through a feature on a second dependency.
  Verify both paths in the diagnostic. Disable the feature everywhere
  and confirm the inactive tool does not prevent a supported build.
* Link the [checksum fixture](0092-binding-generation.md#experiment-on-arm64-macos)
  in debug and release. A pass in either profile gives no waiver for
  the other. Diagnose missing support by symbol, target and profile.
* Change a native object without changing Cargo.lock. Reject stale
  evidence on a warm build. Keep a hosted tool's std dependency out
  of the target runtime report.

## Prototype evidence

The [metadata reader](../../../src/adr_0091_cargo_integration/metadata.rs)
walks the selected non-development edges before the compiler can
accept a Rust dependency. It rejects build scripts and procedural
macros. Run `cargo test --locked --test packages rust::` to exercise
the [generator fixture](../../../tests/packages/rust.rs). One edge
enables the generator and another reaches the same library without
requesting that feature. The diagnostic names both paths. Check,
build, run and host explanation leave the generator's marker absent
and preserve the previous lock. A separate target-specific dependency
blocks the ARM board check with the same lock used on the host.

Before rustdoc or rustc runs on the crate, the [unit checks](../../../src/adr_0091_cargo_integration/bridge/units.rs)
compare Cargo's plan with the selected target, package IDs, features
and permitted library kinds. They match compiler artifacts to the
plan and inspect Rust metadata for target, panic strategy, allocator
hooks and dependency hashes. The default admits core and compiler
builtins. A dependency on alloc requires
[allocator selection](../0130-rust-system-allocator.md) and a compatible
ceiling on each path. The second build must reproduce the dependency
hashes and the set of allocating paths.

The [native import check](../../../src/adr_0071_host_environments/linked.rs)
still applies. A fixture adds a call to `putchar`. The reviewed import
fails admission. The foreign import passes source checking and fails
at link verification. The previous executable survives.

The Rust bridge uses the release profile with ThinLTO in both debug
and release builds of Alunan. Without link-time optimization, the
[hex decoder](../../../examples/rust-hex/README.md) pulled a reference
to `rust_eh_personality` into the link on both Linux architectures.
ThinLTO dropped that reference and kept the abort handler. The final
link must still resolve every required symbol.

[Native Rust std](../0179-native-rust-std.md) requires root permission
and a compatible ceiling on each path. An unoptimized Rust profile
and complete attribution of native object code remain open. Checking dynamic
imports cannot bound the behavior of arbitrary foreign instructions.
