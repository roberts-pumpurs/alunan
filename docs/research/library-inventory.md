# Which library names does Alunan supply?

At `e1705788d0c9e1473e585c6e4f14a4dd6db3f834`, Alunan accepts 250
declaration paths under three reserved roots. Of the 36 under `core`,
22 come from ordinary Alunan source. [Base64](#base64) moved first in
[ADR 1101](../adr/1101-base64-package.md). [ADR 1100](../adr/1100-library-inventory.md) explains
which checks belong in the compiler.

## Reproduce both inventories

Run at the repository root with Git, Python 3.9 or later and the
[installed Rust 1.99.1 documentation](library-inventory-rust.md#reproduce-the-census).
Set `ALUNAN` to an absolute path to the matching compiler. The two
generators run without it. The [lookup check](../../scripts/library-inventory/lookup.py)
and caller checks use it.

```sh
mkdir -p target
inventory_home=$(mktemp -d "$PWD/target/library-inventory.XXXXXX")
html="$(rustc --print sysroot)/share/doc/rust/html"
python3 -B scripts/library-inventory/alunan.py > "$inventory_home/alunan.tsv"
diff -u docs/research/library-inventory-alunan.tsv "$inventory_home/alunan.tsv"
python3 -B scripts/library-inventory/rust.py "$html" > "$inventory_home/rust.txt"
diff -u docs/research/library-inventory-rust.txt "$inventory_home/rust.txt"
python3 -B scripts/library-inventory/lookup.py "$ALUNAN"
```

[The Alunan manifest](library-inventory-alunan.tsv) follows the working
tree and tracked caller files. Compare it at the audited revision. New
callers and line moves can change the diff without changing the API.
In a scratch copy, registering a second public function beside `base64`
raised the count to 251. Replacing the call on line 28 of the codec
test left only line 13 for that file in the Base64 row. The lookup
check now reads the current source, checks each path under its own alias
and requires each retired import to fail.

## Review changes to compiler exports

Run `cargo test --locked --bin alunan registered_exports_have_reviewed_bindings`.
The [test](../../src/adr_0070_core_by_default.rs) checks the two tables
that supply imports. For every registered path it compares the resolved
symbol, type or value namespace, and registration table with the
[reviewed inventory](library-inventory-alunan.tsv). It also checks that
only `core` heads the table of names available without a module import.
The test runs in the ordinary Cargo suite.

A removal can leave a historical row. The [lookup check](../../scripts/library-inventory/lookup.py)
separately rejects retired package imports. To propose a new
compiler path, explain which language rule or provider check requires it,
review the generated row and include it in the change. The test cannot
detect an unqualified operation implemented entirely outside these
tables. Review the [bare-name list](../../scripts/library-inventory/alunan.py)
when changing the parser or lowering.

## Public paths before extraction

| Root | Alunan child modules | Alunan declarations | Rust 1.99.1 child modules | Rust 1.99.1 declarations |
| --- | ---: | ---: | ---: | ---: |
| `core` | 5 | 36 | 125 | 33,245 |
| `alloc` | 0 | 7 | 24 | 270 |
| `std` | 22 | 207 | 177 | 33,891 |
| Total | 27 | 250 | 326 | 67,406 |

Count each public module path below a root, including intermediate
modules such as `std::hal`. Count a module-level declaration once per
path. Exclude methods, fields and variants. Two paths can reach the same
implementation. Neither count measures installed bytes, linked code or
what a minimal program uses. This inventory changes no counts.

Rust's [documented paths](library-inventory-rust.md) span targets,
experimental entries and re-exports. Of those paths, 62,474 fall below
`core::arch` and `std::arch`. Even with those submodules excluded,
4,932 declaration paths remain. Rustdoc omits hidden items. Alunan's
lookup table includes compiler types even where a type fails to check.
Use this comparison to track the scale of public lookup. It cannot
establish parity of features or count distinct implementations.

## Proposed destinations

| Destination | Public paths | Extra names without a path |
| --- | ---: | ---: |
| Language primitives | 14 | 20 |
| Compiler or provider intrinsics | 85 | 19 |
| Explicit packages | 151 | 7 |
| Total | 250 | 46 |

The [Alunan counting rules](library-inventory-alunan.md) distinguish
current visibility, authority and callers from these proposals. A
destination applies to the underlying facility. Two registered names
pass import validation but fail as parameter types, `core::Text` and
`std::fs::File`. The table gives no reason to keep either spelling.

## Implicit dependencies

| Environment | Roots available without declaring a package dependency | Unqualified names |
| --- | --- | --- |
| Alunan | 3 reserved roots, `core`, `alloc`, `std` | 59 recorded bare names, including 13 usable `core` type names and 4 constructors |
| Rust 2024 default | 2 extern roots, `core`, `std` | 108 documented library prelude names, 91 without an experimental label |
| Rust 2024 `no_std` | 1 extern root, `core` | 94 documented library prelude names, 77 without an experimental label |

Alunan starts with core. The two optional roots still need an explicit
path or import. The three roots add no package dependency, allocation
or host request to an empty program. Rust's [prelude counts](library-inventory-rust.md#implicit-dependencies-in-rust-2024)
include macros. Alunan's count includes compiler operations, effects
and four contextual names. The sets differ in scope and overlap the
public path counts.

A single probe distinguishes visibility from type support. The
[registry](../../src/adr_0070_core_by_default.rs) lists 14 names at
`core` itself. [Type resolution](../../src/adr_0043_refinement_aliases.rs)
recognizes `&str` for text. Substituting either `Text` or `core::Text`
for `&str` below produces `unsupported type` at the parameter, even
though importing `core::Text` succeeds.

```alu
fn scalars(a: Unit, b: Bool, c: usize, d: Int, e: Bytes, f: u8,
           g: u32, h: u64, i: i64, j: Float, k: &str) -> Unit {}
fn convert(value: Option<u8>) -> Result<u8, Full> {
    match move value { Some(n) => Ok(n), None => Err(Full), }
}
fn stop() -> Never needs Abort { abort() }
fn main() -> Int {
    match convert(Some(1u8)) { Ok(n) => 0, Err(_) => 1, }
}
```

Other names enter through the compiler. For example, `Full` is an
error and `Abort` is an effect in this probe. Neither is a public
module path. Search [the effect table](../../src/adr_0001_typed_effects/mod.rs)
and [call lowering](../../src/adr_0036_compiler_architecture/lower.rs)
before treating a bare call as a package dependency.

## Follow an import

```sh
rg -n 'fn toolchain|prelude::(module|resolve)|\.deps.get' src/adr_0067_modules/lookup.rs
rg -n 'fn dependencies|facilities.insert|src.provider|host::files' src/adr_0067_modules.rs
rg -n 'fn ident|in m.dependencies|if locked' src/adr_0068_packages.rs
rg -n 'fn (files|selected|validate_bindings)' src/adr_0071_host_environments/mod.rs
```

[Path lookup](../../src/adr_0067_modules/lookup.rs) intercepts `core`,
`alloc` and `std` at the first component. [The registry](../../src/adr_0070_core_by_default.rs)
recognizes module prefixes and resolves exports in the type or value
namespace. [The loader](../../src/adr_0067_modules.rs) records a
reference to `zzAluLib_core_bytes_xorCycle` and collects the matching
source. It checks that each registered export exists and is public.
The file contains private declarations too. An unused import can pass
lookup without selecting the body.

The loader trusts the registered provider files `walkDir`, `sensor`
and `lamp`. [Host selection](../../src/adr_0071_host_environments/mod.rs)
also adds declarations for selected facilities. Follow `files` and
`selected` for dependencies, then `validate_bindings` and the
[operation table](../../src/adr_0071_host_environments/bindings.rs)
for the target and grant. For example, [`readFile`](../../examples/file-reader/src/lib.alu)
needs a directory scope, open, read and close permissions, `Stall`,
and allocation and release for the caller's allocator. Its private
`load` grows the buffer. Its call to [`finish`](../../src/adr_0018_finish/finish.alu)
combines the read and close results.

An ordinary dependency takes a different route. The
[package resolver](../../src/adr_0068_packages.rs) rejects aliases that
claim a reserved root. It checks the dependency's name and library
root, records the edge and checks the graph against the lock under
`--locked`. The loader puts the alias in the importing root's dependency
map. A search for a toolchain path in a lockfile misses the current
implementation.

## Base64

```sh
rg -n 'base64_codec|base64\(' examples/{websocket,issue-auth}/{alunan.toml,src}
rg -n 'encode\(|digest\(' examples/base64/tests/caller/src/main.alu
python3 -B examples/base64/verify.py "$ALUNAN"
```

At the audited revision the WebSocket handshake and the codec test
contained three calls to the compiler-provided encoder. The session
issuer added another caller before [extraction](../adr/1101-base64-package.md).
Follow `base64_codec` in each manifest to find the [encoder](../../examples/base64/src/lib.alu).
It returns `EncodeError.Full` if fewer than four bytes remain for the
next group. Its private `digit` helper uses `bitAnd` to bound the index.
The successful length is at most the size of the destination.

The [handshake](../../examples/websocket/src/handshake.alu) encodes
a 16-byte nonce into 24 bytes and a 20-byte digest into 28 bytes.
The [session issuer](../../examples/issue-auth/src/lib.alu) encodes two
16-byte keys. The callers request entropy. The encoder imports nothing.

The extraction removed one of the 151 proposed package paths. The
remaining 249 declarations include 150 proposed package paths, 85
intrinsics and 14 language paths. The 27 child modules, three roots and
59 implicit names remained unchanged. The table above preserves the
original counts so subsequent moves have a fixed baseline.

## Whole-file reads and ordered keys

[The file reader](../adr/1103-file-reader-package.md) moved from
`std::fs::readFile` to an ordinary dependency in search and store.
This left 248 paths, including 149 proposed package
paths, 85 intrinsics and 14 language paths. It still finds 59 bare
names. The [ordered collection](../adr/1102-ordered-bytes.md) came
from the store itself, so moving it changed no compiler exports.

## Byte fields

[ADR 1105](../adr/1105-byte-fields.md) moved five names from `core::bytes`
into [byte_fields](../../examples/byte-fields/src/lib.alu). The inventory
counts 243 paths, of which 144 are package candidates, 85 are intrinsics
and 14 supply language operations. The 59 bare names, three roots and
27 child modules are unchanged. The lookup check rejects the five old
paths and the earlier Base64 and whole-file reader imports.

## Handshake digest

[ADR 1107](../adr/1107-handshake-digest.md) moved `sha1` to
[handshake_digest](../../examples/handshake-digest/src/lib.alu).
It was the last export of `core::encoding`. The lookup check rejects
both that module and the old function path. The inventory now counts
242 paths and 26 child modules under three roots. Of those paths,
143 are package candidates, 85 are intrinsics and 14 supply language
operations. The 59 bare names are unchanged.
