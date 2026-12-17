# 0068. Build libraries and binaries from package manifests

Status: Proposed

## Context

Which board library does the firmware use? Can its simulator depend on
the same sensor algorithm without depending on the board? Search the
example for the two dependency edges and their corresponding imports.

```sh
rg -n 'members =|^station =|^board =|use (station|board)::' docs/adr/0068-packages.md
```

Follow `board` from the firmware manifest to the library root in
`boards/pico`. Follow `station` from either executable to the shared
library. The imports identify possible providers. Follow the actual
arguments and handler installations to see which capabilities reach
the algorithm.

## Decision

Use Cargo's distinction between a package, its library and binary
[crate roots](https://doc.rust-lang.org/cargo/reference/cargo-targets.html),
and a [workspace](https://doc.rust-lang.org/cargo/reference/workspaces.html).
Use `alunan.toml` for the manifest and `alunan.lock` for the resolved
dependency graph. Keep [module declarations](0067-modules.md) in Alunan
source. A package dependency makes a library available by name. It
grants no filesystem, network or peripheral access.

### One package

```toml
[package]
name = "weather-station"
version = "0.1.0"

[dependencies]
drivers = { package = "sensor-drivers", path = "../sensor-drivers" }
```

Discover conventional roots relative to the manifest.

| Path | Meaning |
| --- | --- |
| `src/lib.alu` | Optional single library, imported as `weather_station` |
| `src/main.alu` | Executable named `weather-station` |
| `src/bin/probe.alu` | Additional executable named `probe` |
| `src/bin/probe/main.alu` | Alternative layout for the same executable |

Require at least one root in a package. Reject duplicate binary names.
Replace hyphens with underscores in library import names. Reject
collisions after normalization and point to both declarations. The
dependency key supplies the local import name. Here `drivers::` refers
to the library of `sensor-drivers`. A package with only binaries cannot
satisfy a library dependency.

The library cannot import its package's binaries. Each binary can use
the library's public API and the package's direct dependencies. Common
code belongs in the library. A binary has its own module tree and
`main`. Keep the [existing single-file workflow](../../README.md)
for programs that need no manifest.

### A workspace with distinct environments

Use separate packages when firmware and simulation need different
dependencies. A second binary in the same package suffices when they
share dependencies. The following example illustrates package boundaries.
It leaves machine selection, startup and hardware bindings to later
decisions.

```text
weather/
    alunan.toml
    alunan.lock
    station/
        alunan.toml
        src/lib.alu
    boards/pico/
        alunan.toml
        src/lib.alu
    firmware/
        alunan.toml
        src/main.alu
    simulation/
        alunan.toml
        src/main.alu
```

```toml
# weather/alunan.toml
[workspace]
members = ["station", "boards/pico", "firmware", "simulation"]
```

```toml
# weather/firmware/alunan.toml
[package]
name = "firmware"
version = "0.1.0"

[dependencies]
station = { path = "../station" }
board = { package = "pico", path = "../boards/pico" }
```

```toml
# weather/simulation/alunan.toml
[package]
name = "simulation"
version = "0.1.0"

[dependencies]
station = { path = "../station" }
```

Each library has a package manifest with its name and version.
The firmware can import `use board::Pico;` and `use station::sample;`.
The simulator can import `use station::sample;`. Reject its attempt
to import `board::Pico` even though both packages share a workspace.

The board package owns physical wiring. The executable chooses which
resources to pass to the library. Selecting `firmware` chooses a program
root. It does not determine an instruction set, grant hardware access
or make the name `pico` special to the compiler.

### Discovery and commands

Without a source argument, locate the nearest ancestor manifest,
starting in the working directory. For a package command, search upwards
for a workspace that lists the package. A manifest can contain both
`[package]` and `[workspace]`. A workspace-only manifest needs no
source root. Resolve explicit member directories relative to the
workspace manifest. Include its root package when present. Reject
duplicate member names and membership in two workspaces. Sharing a
directory ancestor creates no dependency edge.

[Workspace discovery](0162-workspace-membership.md) checks all members
before it selects a package. Each member must resolve inside its workspace
so a command in that directory can find the same lockfile. Declare
dependencies on the package that imports them.

| Command | Selection |
| --- | --- |
| `alunan check examples/stream.alu` | Standalone crate rooted at that file. No implicit package dependencies. |
| `alunan check` | All roots of the current package, or all members at a workspace-only root |
| `alunan check --workspace` | All roots of all workspace members |
| `alunan check -p firmware` | The named member and the libraries it depends on |
| `alunan build -p firmware` | Check and build the selected package's roots |
| `alunan run -p simulation` | Check and run the member's sole binary |
| `alunan run --bin probe` | Select one binary in the current package |

For run, select the sole binary or require `--bin` when several exist. Report the available
names when selection is ambiguous. A file argument always selects
standalone mode. Reject mixing it with package selectors. If an import
fails in standalone mode and the file is a package root, point to the
manifest and the package command. Apply [the same checks](0058-tooling-defaults.md)
to every selected crate before execution or code generation.

### Dependency resolution and identity

Start with [path dependencies](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#specifying-path-dependencies).
Resolve each path relative to the declaring manifest. Require a manifest
at that exact directory and verify its package name. Follow explicit
dependencies recursively. Report cycles with the chain of manifest
entries. A member can depend on an external local package. A dependency
does not inherit access to the importing package's dependencies.

Identify a resolved package by source, package name and version.
Canonicalize local directories for equality during resolution. Two
paths or aliases to one package share its library identity. Two distinct
local directories with identical name and version remain distinct
sources. Diagnose incompatible types with both package origins.
Each crate identity adds its root kind and name. Keep machine and
toolchain inputs in the [build cache](0038-cache-lifetime.md).

Follow [Cargo's manifest and lockfile split](https://doc.rust-lang.org/cargo/guide/cargo-toml-vs-cargo-lock.html).
Keep one versioned lockfile at the workspace root or beside a standalone
package manifest. Record package identities and resolved edges, including
local aliases. Store relative paths for local sources. A lockfile records
the graph and leaves local source contents editable. A lockfile
cannot [authorize a host binding](0074-trusted-declarations.md) or
certify a hardware fact. Check the current
saved files even when the graph is unchanged. Refresh a missing or stale
lockfile on successful resolution. With `--locked`, fail before building
if the graph would change. Commit the lockfile with the project.

[Vendored libraries](0217-vendored-sources.md) opt into recursive content
pins while editable paths keep the rules above.

Registry publishing, remote version selection, feature unification,
build scripts and custom root paths need separate decisions. Reject
unsupported manifest forms and identify the unrecognized key. The
first implementation can compile a workspace entirely from a checkout.

## Tradeoffs and prototype checks

Explicit membership and dependencies cost manifest entries. They let a
reader find every package edge without executing build code. A shared
lockfile means changing one member can update a file used by the others.
Checking one member still need not compile unrelated board code.

1. Run the existing streaming example in standalone mode with an unrelated
   manifest above it. Preserve its behavior and dependency set.
2. Check simulation alone with a type error in the board library. Accept
   simulation, then reject firmware and the whole workspace.
3. Add two aliases for one local library. Accept a policy across both.
   Copy that library to a second path and reject the mixed policy.
4. Add a dependency cycle. Show each manifest and key in order. Remove
   the cycle and reject a dependency on a binary-only package.
5. Move the checkout and reuse the lockfile. Change a dependency path
   and expect `--locked` to fail. Edit a dependency body without changing
   the graph and require the checker to see the edit.
6. Add two roots named probe. Report both paths. Remove one and verify
   that `--bin probe` selects the remaining root.

## Prototype evidence

From [the WebSocket package](../../examples/websocket/README.md),
`alunan check src/bin/server.alu` checks the file in isolation.
The unresolved import diagnostic points to `alunan.toml` and suggests
`alunan check --bin server`. The hint reads the root names without
resolving dependencies or writing a lockfile.

Search the [package tests](../../tests/packages.rs) for
`policy_checks_follow_package_identity`. Two aliases point to the same
library. The program checks a path under one alias and uses it under
the other. Moving the checkout preserves that proof. Redirecting one
alias to a copy first fails under `--locked`. After resolution, the
two policy declarations have different identities even though both
implement the same shared trait and contain the same bytes.

A dependency cycle now reports each manifest and dependency key
in order. A collision such as `my-lib` and `my_lib` identifies both
keys. For an ambiguous binary, the diagnostic lists the matching
`-p PACKAGE --bin NAME` selections.
