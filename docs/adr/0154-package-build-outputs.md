# 0154. Verify every selected binary before installation

Status: Accepted for the prototype

## Question

If the [WebSocket server](../../examples/websocket/src/bin/server.alu)
fails its import check, which client will the next command run?

```sh
rg -n 'fn select|fn inputs' src/adr_0068_packages.rs
rg -n 'fn build|fn link|pending|fs::rename' src/adr_0058_tooling_defaults.rs
rg -n 'originals|unexpected native import send' tests/native-imports.py
```

Follow `Graph::select` to see which roots the command chose. A
[package build](0068-packages.md) selects the client, named client and
server together. Previously the compiler installed the first two
before it linked the server. A failed build could leave three working
programs from two revisions.

## Decision

Keep the previous executables until every selected binary passes code
generation, linking and the [target checks](0069-compilation-targets.md).
Stage each binary beside its destination in a temporary directory.
Share that directory across roots with the same destination directory.
The filesystem then detects colliding names even through directory
aliases or on a case-insensitive volume.

Reject an output that names a loaded source file, a library or binary
root in the resolved graph, a manifest in that graph or the workspace lockfile.
Compare device and inode so hard links count. Standalone commands
protect their loaded sources and skip package discovery.
[ADR 0169](0169-build-inputs.md) extends the check to source names,
Cargo libraries and proof inputs.

Install each checked file by rename. Print the build results after
the last rename. A failed link or import check leaves every previous
executable in place. The compiler needs temporary space for the whole
selection. To trace a missing output, follow the other selected roots
to the first failure.

Each rename is atomic. Readers can observe the interval between
renames. An interrupted installation or a filesystem error during
rename can leave a partial update. The guarantee covers one invocation.
Two separate `--bin` commands install independently. Package resolution
can still update the lockfile before compilation unless the caller
supplies `--locked`.

## Evidence

The [native import test](../../tests/native-imports.py) builds two
programs that start a write deadline. It then adds a write to the
client alone and supplies both link steps with an executable that
calls `send`. The server fails verification. The test compares both
installed files byte for byte, checks for leftover files and repeats
with both programs allowed to send.

The [package tests](../../tests/packages.rs) point two workspace
outputs at one directory and try to overwrite a manifest through a
hard link. Both builds fail before installation.
