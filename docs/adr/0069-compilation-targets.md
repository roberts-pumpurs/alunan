# 0069. Select a compilation target independently of the program and board

Status: Proposed

## Context

Can the weather station firmware and its simulator both represent a
byte count of 4294967296 in `usize`? Which one uses the Pico's pins?

```sh
rg -n 'board =|use board::|^station =' docs/adr/0068-packages.md
rg -n -- '--target|4294967296|thumbv6m-none-eabi' docs/adr/0069-compilation-targets.md
```

Follow the firmware's dependency to the board library and the calls in
its binary root to see which resources it uses. The package graph alone
cannot answer the integer question. Find the build command too. With
the selections below the simulator has 64-bit `usize` and the firmware
has 32-bit `usize`. Only the simulator can represent that count.

```sh
alunan check -p simulation --target aarch64-apple-darwin
alunan check -p firmware --target thumbv6m-none-eabi
```

These are proposed commands for the [workspace example](0068-packages.md).
The [implementation checklist](../implementation.md) tracks current support.

## Decision

Use [Rust target names](https://doc.rust-lang.org/rustc/platform-support.html)
and the [Cargo spelling of --target](https://doc.rust-lang.org/cargo/commands/cargo-build.html#compilation-options).
A compilation target identifies the machine and binary interface the
compiler must produce. The compiler can run on a different machine.

| Choice | Where to find it | What it determines |
| --- | --- | --- |
| Package and crate | `-p`, `--bin` and [the manifest](0068-packages.md) | Source roots and dependency graph |
| Compilation target | `--target` or the compiler's native default | Instruction set, data layout, ABI and output format |
| [Host environment](0071-host-environments.md) | Requested bindings and explicit application wiring | Implementations and initial grants for this execution |
| Chip and board | Imported packages and initialization calls | Concrete peripherals, physical connections and memory regions |
| Grants | Launcher or trusted startup and subsequent capability flow | Actual authority available to this program |

Every target starts with [core only](0070-core-by-default.md).
The target constrains which providers are compatible. A platform ABI
can require a particular import protocol. Selecting it supplies no
[grant](../host/registry.md). A board library can require a compatible
machine, but importing it never changes the compilation target.

### Target names and facts

Resolve the complete name against a versioned table shipped with the
toolchain. Treat names as keys. Do not infer the ABI by splitting the
name at hyphens. The following rows define the proposed target set.
Only arm64 macOS is in the [first native pilot](0039-native-backend.md).

| Target | Pointer and usize bits | Executable output | Available platform profile |
| --- | --- | --- | --- |
| `aarch64-apple-darwin` | 64 | Mach-O | [macOS](../host/darwin.md) |
| `aarch64-unknown-linux-gnu` | 64 | ELF | [Linux](../host/linux.md) with the GNU ABI |
| `x86_64-unknown-linux-gnu` | 64 | ELF | Linux with the GNU ABI |
| `wasm32-wasip2` | 32 | WebAssembly component | [WASI 0.2.12](../host/wasi.md) |
| `wasm32-wasip3` | 32 | WebAssembly component | [WASI 0.3.3](../host/wasi.md) |
| `thumbv6m-none-eabi` | 32 | Freestanding ELF | Bare metal, no default OS services |

All listed targets are little-endian. The WASI rows pin Alunan's
reviewed bindings for each component ABI. Changing a WIT revision
requires a new binding review even if the target name stays the same.
[Armv6-M](https://doc.rust-lang.org/rustc/platform-support/thumbv6m-none-eabi.html)
covers multiple processors. Two boards can use the same target while
requiring different startup code, link layouts and peripheral grants.
A flashable image such as UF2 is a later board packaging step.

For each enabled target, record the baseline instruction set and required
features, byte order, pointer and integer layouts, scalar alignments,
calling convention, object format and platform ABI. Associate a backend
recipe with the target for code generation, linking and any component
assembly. Use the same resolved facts throughout a command. Keep those
facts separate from a board's RAM size, pin assignments and live devices.
An application cannot override these facts in its manifest or source.

### Selection and discovery

1. Select the program roots under [ADR 0068](0068-packages.md).
   Accept one `--target` on check, build or run, including standalone
   file commands. Apply it to every selected crate and its library
   dependencies. Reject repeated or unknown target names.
2. With no argument, use the toolchain's native target. If the toolchain
   cannot identify a supported default, require an explicit choice.
   Never fall back to another target after a check fails.
3. Keep the target out of dependency resolution for this first model.
   Share the package lockfile across targets. Check each selected root
   under the chosen target, including private helpers. A workspace check
   uses one target for all members. For mixed firmware and simulation,
   check each package separately as above. Never skip an incompatible
   member to make a workspace check pass.
4. Provide `alunan targets` to list known names, the native default and
   which targets have checker data, a build backend and a runner.
   Distinguish toolchain support from locally missing tools. Include
   the resolved target in target-dependent diagnostics and build output.

An explicit command makes cross-compilation easy to reproduce when it
appears in a checked-in build recipe. A reader of the source alone
cannot recover a developer's last selection. Keep the command beside
the project's build instructions. Defer manifest defaults until a
project needs another place to make this choice.

### What each command proves

**Check.** Resolve target facts before checking literals, layout,
[index arithmetic](0041-indexing-and-arithmetic.md) and refinements.
Use the target's representable ranges even when the compiler process
uses wider integers. A literal assigned to `usize` must fit without
truncation. Give the user the failing value and target.

```text
error: 4294967296 does not fit usize
  target: thumbv6m-none-eabi
  largest value: 4294967295
```

Check ordinary library contracts without requiring a live device.
A library can declare a service requirement that a caller must satisfy.
When checking a complete program, verify that each direct host request
and installed handler has a compatible binding under the selected
[host contracts](../host/contracts.md). Report a missing binding at the
operation with the call path to the selected root. A declared effect
cannot supply an absent implementation. A generic user service may
instead be handled entirely in Alunan.

Check known machine incompatibilities before code generation. For
example, reject a board provider requiring Armv6-M in a Darwin binary.
A simulator implementing the same portable interfaces need not import
that provider. Leave host configuration and grant availability to
startup or the operation that validates them. Source checking requires
no linker, SDK installation or connected board.

**Build.** Run the same checks, then require a backend and the target's
build tools. For [the macOS pilot](0040-compiler-distribution.md) use
Clang and the SDK located by xcrun. Verify that the C implementation
agrees with the target's layout and ABI before accepting the artifact.
A missing tool, unsupported translation or incompatible object fails
the build. Never use native defaults to fill a missing cross toolchain.

A freestanding executable also needs startup code and a concrete memory
layout. Reject an incomplete image at link time. Check linked sections
against the supplied regions. A successful link does not prove a bound
on dynamic stack or heap usage. A successful check alone promises
neither a linked image nor a working peripheral.

**Run.** Apply the same program checks and require a compatible execution
method. The interpreter must honor the selected arithmetic and host
bindings. If it cannot, reject that execution method. A foreign image
requires a compatible runner. Never execute it under the native ABI or
flash a connected board implicitly. Running the simulation package on
Darwin checks Darwin arithmetic. Check the firmware separately to catch
32-bit failures.

### Artifacts and reuse

Separate outputs by resolved target, package identity and crate root.
An explicit native target and the same implicit default share an
identity. Include target facts in every [cached query](0038-cache-lifetime.md)
that reads them. Reuse parsing across targets when its inputs agree.
Recheck target-dependent proofs, provider compatibility and layout.
Include backend versions, flags, SDK, startup objects, link inputs and
binding revisions in the build steps that consume them. Two boards
sharing a target cannot reuse a final image when their link inputs differ.

## Boundaries for later decisions

Keep board selection out of the target name. Let a new board reuse an
existing machine description through ordinary packages. A new ABI needs
toolchain support. Specify trusted host providers, the entry convention,
board startup and runner registration separately. This proposal adds
no board keyword, conditional compilation syntax or custom target files.

## Checks for the prototype

1. Check 4294967295 and 4294967296 as `usize` on both example targets.
   Accept the first on both and the second only on Darwin. Repeat in
   both orders with warm caches and the same lockfile.
2. Check a portable library for both machines. Introduce a 64-bit-only
   assumption in an unused private helper. Reject the 32-bit check.
3. Select the simulation and firmware packages separately. Verify that
   the simulator has no board dependency. Select the whole workspace
   for Darwin and diagnose the incompatible firmware provider.
4. Request an unsupported filesystem binding on the freestanding
   target. Reject check, build and run at the same source operation.
   Supply an in-memory handler for a user service and accept it.
5. Remove the native linker. Check still succeeds. Build explains which
   tool the selected target needs. With no runner, reject run without
   attempting a native launch or altering a device.
6. Build two images with different memory maps for the same machine.
   Reject an overflowing section and verify that the other board's
   successful image cannot satisfy the failed build.
