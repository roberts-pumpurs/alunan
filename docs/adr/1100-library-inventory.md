# 1100. Keep only language primitives in the base

Proposed for [Wave 9](../post-wave-6.md#wave-9-keep-the-base-small-and-ship-external-packages)

## Does a WebSocket handshake need an allocator to encode its key?

```sh
rg -n 'Entropy.fill|encode\(|base64|digest\(' examples/websocket/src/handshake.alu
rg -n 'base64|fn digit|Full|bitAnd' src/library/base64.alu src/adr_0070_core_by_default.rs
rg -n 'fn toolchain|facilities.insert|src.provider|host::files' src/adr_0067_modules*
```

[The client](../../examples/websocket/src/handshake.alu) fills 16 bytes
with entropy. It supplies the 24 bytes for the key and 28 for the proof.
[The encoder](../../src/library/base64.alu) borrows both slices. It needs
neither entropy nor an allocator. Follow `digit` for the alphabet and
[the constraint checker](../../src/adr_0061_constraint_checking.rs) for
the bound on `bitAnd(bits, 63)`. Searching for `base64` alone misses
both the private helper and the reason its index is safe.

## Decision

Narrow [ADR 0070](0070-core-by-default.md). Keep core available by
default and keep the standard library smaller than Rust's. Require a
language rule for each name in the base. Writing into caller storage
makes a formatter usable without allocation. It gives the formatter no
special place in lookup.

Use the [inventory](../research/library-inventory.md) to review each
path. Separate the public name from what the compiler has to implement.

| Keep in the language | Why the checker needs it |
| --- | --- |
| `Unit`, `Bool`, `Int`, `usize`, `u8`, `u32`, `u64`, `i64`, `Float` | [Scalar types](../../src/adr_0017_union_types.rs) give literals, conditions, counters, indices and arithmetic their types and ranges. |
| Branches, loops, return and `Never` | [Control flow](../../src/adr_0046_never.rs) determines which paths can continue and which owners still need cleanup. |
| Arrays, borrows, slices, `Bytes` and `&str` | [Type resolution](../../src/adr_0043_refinement_aliases.rs) distinguishes byte and text views. Bounds, lifetimes, initialized storage and exclusive access constrain reads and writes. The registered `core::Text` spelling fails as a type. |
| `Result`, `Option` and their constructors | [Lowering](../../src/adr_0036_compiler_architecture/lower.rs) checks payloads, moves and the control paths for propagation and matching. |
| Traits, effects, handlers and restrictions | [Effect resolution](../../src/adr_0001_typed_effects/mod.rs) and [restrictions](../../src/adr_0081_execution_restrictions.rs) check calls, callbacks and implementations. A permission in a signature supplies no service. |

Keep compiler support narrow at the following boundaries.

* [Unsigned conversions and bit operations](../../src/adr_0114_unsigned_bits.rs)
  depend on the target width. The checker must prove shift counts and
  preserve range facts. The same distinction applies to checked and
  wrapping arithmetic. A codec's choice of shifts and padding belongs
  in package source.
* The compiler must check the validity of a text view, ownership across
  growth and release, and control flow on failure. Those checks do not
  justify built-in search, path matching, error combination or growth
  policies. For example, the compiler [specializes `finish`](../../src/adr_0036_compiler_architecture/lower/errors.rs).
  Preserve both results and any live owner before replacing it.
* Keep the checks that tie an allocation to its allocator, a handle to
  its grant, a loan to its worker join and a foreign call to its reviewed
  signature. The compiler controls which operations can reach a
  [host binding](../../src/adr_0071_host_environments/bindings.rs).
  Keep collection algorithms, device protocols and I/O loops in explicit
  packages. A wrapper cannot grant itself access to the underlying operation.

## Which paths require an intrinsic?

The [manifest](../research/library-inventory-alunan.tsv) marks 85 public
paths. Keep the underlying operations behind explicit access. Do not add them
to the implicit prelude.

| Paths | Required check |
| --- | --- |
| 62 effect paths | [Host validation](../../src/adr_0071_host_environments/mod.rs) prevents a user handler from replacing a trusted service. [Bindings](../../src/adr_0071_host_environments/bindings.rs) associate operations with target grants. The count includes multiple paths to the same effect. |
| 21 functions | Follow each row's `hook` into host validation. Socket, directory, process, device, memory and WASI scopes restrict who can issue requests. [Worker scopes](../../src/adr_0071_host_environments/parallel.alu) constrain ownership and loans through join. Keep any ordinary work around the protected operation in packages. |
| `alloc::Allocator` | [Buffer lowering](../../src/adr_0036_compiler_architecture/lower/buffers.rs) ties the owner to the allocator that can release it. |
| `core::rust::RustError` | [Bridge signatures](../../src/adr_0092_binding_generation.rs) and [module loading](../../src/adr_0067_modules.rs) share a result error identity even when the caller ignores the error. |

The 19 unqualified intrinsics outside these paths comprise 11 unsigned
operations and conversions, two forms of addition, three text operations
and three error types. [Call lowering](../../src/adr_0036_compiler_architecture/lower.rs)
uses `Utf8Error`, `Overflow` and `BoundsError` to type results. Keep the
checks for valid text, arithmetic and bounds. Revisit the error names
when their callers can supply the same result types through packages.

[`appendToolEntry`](../../src/adr_0071_host_environments/child.alu)
runs in a trusted file but only checks and encodes bytes. The process
grant belongs to the later launch. Move the encoder to a package.
Likewise, keep the permission check for the [directory cursor](../../src/library/walkDir.alu)
separate from the loop that visits entries.

## Consequences

Move Base64 first. The [caller audit](../research/library-inventory.md#base64)
identifies both imports, the built-in error and the lookup entry to
retire. A package adds a manifest and lock edge to trace. In exchange,
a reader can find the chosen implementation through the caller's own
dependencies. Keep first-party packages subject to the same rules as
other dependencies. An import grants no allocator or host access.

Count publicly resolvable paths before and after each move. Retain the
separate count of implicit names so moving a path cannot hide a new
compiler fallback. Check actual callers before removing the old path.
The inventory records the present compiler. This decision changes no
lookup, package, provider or installation.
