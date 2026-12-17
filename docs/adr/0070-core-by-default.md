# 0070. Start every crate with core and add libraries explicitly

Status: Proposed

## Context

Does matching a line require a heap or a console? Start with the
[streaming pilot](../../examples/stream.alu).

```sh
rg -n 'fn (main|search|matches)|Buffer|Allocator|Stdout|Stdin' examples/stream.alu
```

`matches` compares borrowed bytes. Follow `Buffer` in `search` to find
where a long line can request storage. Follow `with Terminal` to find
the stdout request. A program that uses only the matcher should work
on a machine with no allocator, console or operating system.

## Decision

Make `no_std` the default for every library, executable, test and
standalone file on every [compilation target](0069-compilation-targets.md).
There is no opt-out attribute. The toolchain can
[ship the standard library](0040-compiler-distribution.md) without
including it in a program.

| Layer | How it enters a crate | What it provides |
| --- | --- | --- |
| Language and core | Always available | Scalar types, arrays, slices, borrows, checked arithmetic, traits, effects and operations on caller storage |
| alloc | Explicit `alloc::` path | Allocator interfaces, arenas and collections that can request storage |
| std | Explicit path to a facility such as `std::io` | Portable services and library algorithms built on selected contracts |
| Host providers | [Resolve the executable's requests](0071-host-environments.md) | Concrete implementations for a target and environment |

Reserve `core`, `alloc` and `std` as toolchain roots in
[module resolution](0067-modules.md). Reject dependencies that shadow
them. The implicit prelude contains language primitives, `Bytes`,
`Option`, `Result` and their variants. Keep the existing language
effects, including Alloc and Free, available for writing contracts.
Naming an effect contributes no implementation.

Core has no dependency on alloc, std or a host provider. It can define
an interface that a caller implements. It cannot reach a host operation
or request dynamic storage internally. A generic operation that invokes
a caller's callback must propagate the callback's effects. Formatting
into a supplied slice belongs in core. Growing the destination requires
an explicit allocator.

### Adding one facility

The following fragments show independent choices. No manifest or
crate-wide switch enables a larger prelude.

```text
// A complete core-only helper.
fn containsByte(bytes: Bytes, value: u8) -> Bool {
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == value {
            return true;
        }
        i += 1;
    }
    false
}
```

```text
// A module that grows buffers imports its storage types.
use alloc::{Allocator, Buffer, OutOfMemory};
```

```text
// A separate console adapter can write borrowed bytes without a heap.
use std::io::{Stdout, WriteError};

fn emit(bytes: Bytes) -> Result<Unit, WriteError> needs Stdout {
    Stdout.line(bytes)
}
```

An explicit `use` or qualified path resolves the named interface.
Importing a type alone installs no service. The stdout helper uses
[the library's line loop](../host/library.md) and the counted write
binding. It needs no stdin, filesystem, network or system allocator.
A library that uses alloc can run on a fixed arena supplied by its
caller under the [same allocation rules](0004-allocation.md).

Keep toolchain facilities independently selectable. A module inside
std must declare its own dependencies. A file reader that grows a
buffer can depend on alloc. A reader that fills a slice must remain
usable without the growing reader. Do not initialize a global heap,
thread pool, logger, unwinder or process environment on the strength
of an import. A facility that needs one must account for it explicitly.

### Dependencies and final size

Resolve each crate independently. A dependency's imports never extend
the caller's prelude. Follow resolved declarations through aliases,
re-exports, generic instantiations and handlers. A wrapper can bring in
a library algorithm through a dependency. Its declared effects still
have to reach the caller. A dependency cannot choose a host provider,
install a global allocator or enable services for its siblings.

Keep two questions separate.

1. **What must check?** Check every declared body in the selected
   crates, including unused private helpers. Apply the same target and
   effect rules before optimization. A dead branch cannot excuse a
   missing permission.
2. **What must ship?** Start with the executable entry, required startup
   and exported entry points. Follow code, data, callable values,
   handlers and cleanup that execution can reach. Include only required
   library definitions and provider operations. For an indirect call
   include every possible destination unless the compiler proves a
   smaller set. An unused import, an unused helper or a spare permission
   in a signature cannot by itself pull in a service implementation.

A program can therefore use a core-only function from a library that
also exports allocating functions. A re-export can obscure the original
dependency. The [host report](0071-host-environments.md#explaining-a-build)
must show the chain that brought each optional facility into the image.

A native executable can still require platform startup, system libraries
or compiler helpers for its ABI. Account for these separately. A helper
that secretly allocates or calls an unrequested service violates the
program's contract. Reject the translation if the backend cannot satisfy
it. This decision promises no fixed executable size.

### Existing examples

The current interpreter recognizes Stdin, Stdout and buffer operations
directly. Keep the [prototype checklist](../implementation.md) as the
record of that behavior. When adopting this proposal, add explicit
imports to examples that use those facilities. The streaming example
needs the alloc imports above and the stdin, stdout and error types
from `std::io`. Preserve its explicit allocator parameter and service
effects. Keep standalone file commands working without a manifest.
Do not add a compatibility prelude that silently imports std.

## Checks for the prototype

1. Build the byte matcher with only core installed. Inspect its reachable
   symbols and imports. Expect no allocator, console or other host service.
2. Add an unused stdout import with the interface installed. Check the
   name and verify that the final image still has no stdout binding.
3. Link a fixed-buffer writer and a separate arena-backed growable
   buffer. The first requires only its writer. The second requires no
   system heap or OS services. Count requests through the supplied arena.
4. Add an allocating function to a dependency beside the pure matcher.
   Check its body. Verify that only using the matcher leaves allocation
   out of the image. Call the allocating helper and require its effects.
5. Compare a minimal executable, a stdout writer and streaming grep on
   the same target with identical build settings. Record section sizes,
   retained library definitions and imported host operations. Explain
   each addition and repeat without optimization.

## Prototype evidence

Run `cargo build --locked` and `python3 docs/research/pilot/core_only.py`
on an arm64 Mac. The [script](../research/pilot/core_only.py) compares
`explain --host` with the symbols and sections of each executable, then
runs it. It links the same `dump-c` output twice with Apple Clang and
debug info off. These are Mach-O section sizes in bytes on macOS 27.0.1
with Apple Clang 21.0.0 and SDK 27.2. Each pair lists `-O0` first and
`-O2` second.

| Program | Code, `__text` | Literals, `__cstring` | Unwind info | Host calls |
| --- | ---: | ---: | ---: | --- |
| Empty or unused stdout import | 64 / 8 | 0 / 0 | 96 / 88 | None |
| Unused stdout permission | 108 / 8 | 0 / 0 | 96 / 88 | None |
| Matcher alone or beside grow | 580 / 8 | 4 / 0 | 96 / 88 | None |
| Grow in a fixed arena | 1908 / 8 | 7 / 0 | 120 / 88 | None |
| Write a line | 3520 / 372 | 5 / 5 | 120 / 88 | write, signal, errno access |
| [Streaming grep](../../examples/grep.alu) | 6860 / 1532 | 131 / 131 | 136 / 104 | Same plus read, malloc and free |

The unused stdout permission leaves an empty service argument at
`-O0`. The unoptimized command previously used 240 bytes of code on this
toolchain. Removing the host setup and cleanup calls saves 132 bytes.
Neither build imports a writer.

Does an unused `NetAccept` permission put a large buffer in thread-local
storage? Search for `names.is_empty` in the
[provider selection](../../src/adr_0071_host_environments/mod.rs)
and `let reserve` in the [backend](../../src/adr_0039_native_backend/mod.rs).
On macOS and Linux a command with no reachable host request or directory
input uses ordinary static storage above the stack cutoff. A directory
argument still needs a grant at launch even if the body never opens a
file. The [package tests](../../tests/packages.rs) check both cases.

Both unoptimized matchers keep `contains` and
[find](../../src/library/find.alu). Neither links buffer growth.
Removing `Free<A>` from the unused helper still fails at `Buffer.free`.
Removing `Free` from its caller fails at `grow`.

The arena program keeps append, release and arena callbacks at `-O0`.
A separate build counts two requests for 3 and 6 bytes. Nine bytes
suffice and both blocks get a release call. With eight bytes the
second request fails and cleanup releases the first block. Clang
reduces the constant inputs of both matchers and the successful arena
program to a return at `-O2`.

The line program calls [line](../../src/library/line.alu) and
[writeAll](../../src/library/writeAll.alu). The provider ignores
SIGPIPE and checks errno on write failure. Grep also reads input,
measures its argument with `strlen` and grows the line buffer.
At `-O2` grep retains the system allocator callbacks and line writer.
The script lists stack checks and memory copy or clearing routines
separately in the full import list. The measurements cover these
programs and toolchain versions. They set no size limit.
