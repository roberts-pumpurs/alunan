# 0179. Admit Rust std for a native executable

Accepted for arm64 macOS and arm64 and x86-64 Linux.

## Question

Why does a [word counter](../../examples/rust-std/words/src/lib.rs)
need permission to load debug images and write diagnostics?

```sh
rg -n 'native-std|runtime|allocator|Foreign<' examples/rust-std
rg -n 'runtime_paths|Runtime::Std|native_std' src/adr_0091_cargo_integration*
rg -n 'native_std|dl_iterate_phdr|_dyld' src/adr_0071_host_environments/linked.rs
(cd examples/rust-std && ../../target/debug/alunan explain --host --locked)
```

Follow the compiled unit from its Cargo edge to the target's std
metadata. The native panic handler can print diagnostics and walk
the stack even with panic set to abort. A probe that copied its input
to a vector pulled in file, environment and output imports on both
platforms. The name of the Rust function alone cannot show this.

## Decision

Keep core as the default. Each incoming dependency path must permit
`runtime = "std"` when the selected Rust unit depends on std. Identify
the libraries in std's dependency closure by target name and compiler
hash. Preserve the separate core and alloc classifications. Check
the actual compiled units before and after creating the static library.
A Cargo feature named std has no authority.

The executable root must select `allocator = "system"` and
`native-std = true` under `[rust]`. A library may permit std for its
implementation while the command author declines the process-wide
imports. A command may also supply the [allocator](0130-rust-system-allocator.md)
without accepting those imports. Recheck both choices under `--locked`.
A permissive ceiling alone leaves the core runtime in place.

Only a build with std evidence uses Rust's panic handler and the wider
[import list](../../src/adr_0071_host_environments/linked.rs). The bridge
keeps its length checks and global allocator. Linux links Zig's unwind
support for backtraces. Rust still aborts on panic. The executable
import check rejects unlisted names, including `putchar`. It cannot
attribute a shared symbol to one crate or restrict the arguments of
calls such as `open` or `syscall`. The [foreign effect](0090_rust_support/0090-foreign-interfaces.md#unreviewed-execution)
accepts ambient process authority. Require Foreign for the selected
instance, Abort and Stall. The existing byte-sum review remains core
only. No new function or build script gains review.

[ADR 0232](0232-rust-native-entropy.md) checks std imports in a second
link without Alunan host adapters. It adds a separate grant for one
Rust crate that seeds a hash map. [ADR 0251](0251-rust-entropy-graph.md)
extends that check to a separately approved dependency graph.
[ADR 0258](0258-rust-entropy-sources.md) binds that approval to the
local library manifests and files rustc used. A single-crate grant
still rejects a crate with dependencies.

## Checks

Run `cargo test --locked --test packages rust::` and
`sh tests/rust-std.sh`. Install both Linux GNU targets for the pinned
nightly before running the script. Check a std unit shared between
a transitive std edge and a direct alloc edge. Show both paths and
refuse the program. Raise the second ceiling, then run beside the
reviewed byte sum. Remove the root grant and require check, build
and run to fail even with a matching lock. A panic must print the
fixture message and terminate the child with SIGABRT.
