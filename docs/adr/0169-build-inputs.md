# 0169. Keep executables out of package inputs

Status: Accepted for the prototype

## Question

Can `alunan build --bin server -o src/bin/command/mod.alu` overwrite
the [WebSocket client's parser](../../examples/websocket/src/bin/command/mod.alu)?
Why would the reverse build, `--bin client`, need to protect a server proof?

```sh
rg -n 'mod command|server::' examples/websocket/{src/bin/client.alu,verification.toml}
rg -n 'let selected|let install|reserved_output' src/adr_0058_tooling_defaults.rs
rg -n 'checked_inputs|roots.push' src/adr_0110_verification/mod.rs
rg -n 'src_path|roots.insert' src/adr_0091_cargo_integration/metadata.rs
```

The server never loads the client parser. When a package enables the
[version proof](../../examples/websocket/verification.toml), the compiler
checks the server even for a client build. Follow the verification plan
to see which extra roots it checks. Only the selected binaries get installed.

## Decision

Before [staging an executable](0154-package-build-outputs.md), check
the destination against the files the command used. Compare device and
inode so a hard link with a different name counts. Include the following
files along with the package manifests, roots and workspace lock.

* Keep sources from every checked root and the files listed in each
  required proof's verified input hashes.
* Keep the manifests and library roots reported by Cargo for direct and
  transitive libraries. A crate can put its library in `entry.data`.
  Follow the selected dependency paths to find its manifest and `[lib]` entry.

A new file can change what the next command discovers. Reserve `.alu`
names under each resolved package's `src`, `.rs` names under each
selected Rust crate and the contents of declared proof directories.
Check each existing parent before creating directories. Two symlinks
can lead into `src` and back out to a shared module. A `target` link
into a proof project can change the project even on a failed build.

This rules out some harmless filenames. It lets the compiler protect
the client parser without parsing the client or requiring its capabilities.
Standalone builds protect their loaded files and skip package discovery.
The lock format and the program's permissions stay the same.

## Limits and evidence

These checks cover executable installation. They do not enumerate arbitrary
assets read by Rust, or detect every alias of a file the compiler never
loaded. Another process can change the filesystem between the check and
the rename.

The [package tests](../../tests/packages.rs) try to add a binary through a
directory alias and point `target` at a proof project. The [Cargo test](../../tests/packages/rust.rs)
uses a hard link to a transitive library. The [proof test](../../tests/verification.py)
builds the client with the server claim enabled and compares the files
after each refused installation.
