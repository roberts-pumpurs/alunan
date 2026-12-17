# 0040. Use Apple's command line tools for the first native builds

Status: Accepted

## Context

Can someone run a finished grep without installing a compiler? Search
the [pilot](../../examples/grep.alu) for the services the program uses.

```sh
rg -n 'needs |Input.read|Output.line|Buffer.free' examples/grep.alu
```

Follow each request to its [host implementation](../grep.md#provisional-host-and-library-contracts).
The source explains which services grep needs. To discover which
system libraries provide them, inspect the linked executable. The
[distribution experiment](../research/compiler-distribution.md) does
this for a small test program.

## Decision

Ship a prebuilt Alunan compiler for arm64 macOS with its standard
library. Only contributors building the compiler need Rust. A user
who installs the release can check source and run the interpreter
with that package alone.

The [packager](../../scripts/package-macos.py) takes regular files under
`examples/` and the [Vim script](0284-suspension-sites.md) from Git
`HEAD`. This excludes local builds, uncommitted edits and symlinks. Run `python3 -B tests/package-macos.py` to check
the archive contents.

For a native build, use Apple's installed Command Line Tools or Xcode.
Find Clang and the macOS SDK through `xcrun`. Alunan generates
[C11](0039-native-backend.md) and invokes Clang. A user runs one
Alunan command and never has to edit or compile the generated C by hand.

If the tools are missing, explain which step needs them and show
`xcode-select --install`. Keep source checking available. Include
the selected toolchain and SDK versions in the [native cache inputs](0038-cache-lifetime.md)
and show them in the build trace.

## Tradeoff

This keeps the Alunan download small. A fresh Mac needs an extra
installation to build native programs. Two Macs can have different
versions of the tools. Pin the toolchain for release builds and record
its version when investigating differences.

Revisit a bundled toolchain if setup problems keep users from building
programs, if they need to build offline on a clean Mac or if differences
between installed versions cause recurring failures.

## Checks for the pilot

- On a Mac without developer tools, check the pilot and run the
  interpreter. Request a native build and verify the setup diagnostic.
- Install the Command Line Tools alone. Build grep without Rust or the
  full Xcode app and run the [behavior cases](../grep.md).
- Copy just the executable to a compatible Mac without Alunan or
  developer tools. Check the same output, diagnostics and exit status.
