# Alunan public paths before extraction

At `e1705788d0c9e1473e585c6e4f14a4dd6db3f834`, the resolver accepts
250 declaration paths under three reserved roots. [The manifest](library-inventory-alunan.tsv)
has one row per path, plus 46 rows for names that have no toolchain path.

Run the [generator](../../scripts/library-inventory/alunan.py) from the checkout
root with Git and Python 3.9 or later. It reads working files, prints counts
to standard error and writes the sorted table to standard output.

```sh
mkdir -p target
python3 -B scripts/library-inventory/alunan.py > target/current-library.tsv
diff -u docs/research/library-inventory-alunan.tsv target/current-library.tsv
rg '^core::encoding::base64\b' docs/research/library-inventory-alunan.tsv
```

| Measure | Count | Rule |
| --- | ---: | --- |
| Implicit roots | 3 | `core`, `alloc`, `std` resolve without a package edge. |
| Public modules below roots | 27 | Count every distinct module prefix, including `std::hal` and `std::board`. Including roots gives 30. |
| Public declaration paths | 250 | 113 in `SOURCES` and 137 in `LIBRARIES`. Exclude methods, fields, variants, private helpers and implementations. |
| Implicit names | 59 | 13 usable bare core names also have paths. Another 46 have only a bare spelling. |

The five pairs of paths for `FsList`, `ListError`, `FsClose`, `NetSend`
and `NetReceive` share symbols. Search the `symbol` column to find each pair.
The compiler accepted all 250 declaration paths and 30 module paths
together under separate import aliases.
Using `core::Text` or `std::fs::File` as a parameter type then failed with
`unsupported type`. Both rows say `unsupported`. The compiler recognizes
`&str` and distinguishes `ReadFile` and `AppendFile`.

## What enters scope

[ADR 0070's lookup tables](../../src/adr_0070_core_by_default.rs) define the
qualified paths. [Tree::path](../../src/adr_0067_modules/lookup.rs) checks
the roots first. It follows module aliases, imports and globs in the type
and value namespaces. [Tree::resolve and load](../../src/adr_0067_modules.rs)
rewrite references to symbols and load matching source files until no new
facility is required. An unused import can pass validation without loading
the implementation. Nine exports in `walkDir.alu`, `sensor.alu` and
`lamp.alu` carry the provider flag.

The compiler has no single prelude table. The count combines the 13 core
names with four variants, eight effects, six error or cleanup names,
24 functions or callback forms and four contextual names [in the
generator](../../scripts/library-inventory/alunan.py). The contextual names
are `Copy`, `Capability`, `NoRaise` and `Wait`. Count a spelling once even
when several rules recognize it. For example, `Alloc` can appear in both
`needs` and `forbids`. The count excludes syntax such as `&str`, slices,
operators, literals, `Catch` and `CatchPanic`. It also excludes receiver
methods and package-specific Rust imports. Review the manual list when
adding a compiler spelling outside the tables.

[Sources::load_root](../../src/adr_0007_explicit_effects/sources.rs) can
send a standalone file through the flat resolver. `flat_imports` consumes
module-level `alloc::*`, `std::io::*` and `std::fs::*`. `check_flat` checks
optional names against their first registered origin and exempts
`OpenError`, `CloseError`, `SyncError`, `PathPolicy` and `File`.
`uses_modules` switches to module resolution for qualified paths, other
imports, selected writer methods and free library calls through these
globs. `Stdout.line` can lower to a runtime write in flat code. It differs
from the free function `std::io::line`.

[Graph::visit and resolve](../../src/adr_0068_packages.rs) validate package
names and aliases, follow local or vendored paths to library roots and
check the lock under `--locked`. The lock records relative sources,
dependency aliases and vendored checksums. `Tree::dependencies` makes each
crate's direct aliases available in that crate. A package cannot claim a
reserved root. `use foreign rust` and `use reviewed rust` have their own
module-level import path. The collector rewrites `Foreign<rust::alias>`,
`Alloc<rust::system>` and `Free<rust::system>`. A Rust call returning a
result can select `core::rust::RustError` without spelling the error.

## How to read an item

- `source` points to the declaration or a compiler rule for the spelling.
  `symbol` gives the rewritten name. `hook` points to a matching constant
  in the host or Rust bridge code. Search for that constant to find special
  treatment such as the trusted `WALK_TREE` check.
- `authority` lists declared needs, service names or the resource the
  caller supplies. `E` comes from the caller. A dash means no recorded
  requirement. For an effect or trait, the column combines needs across
  methods. For example, `Stdout.writeWhenReady` needs `Suspend` and
  `Stdout.write` does not. Importing an effect grants nothing. `bindings.rs` lists
  candidate [binding lines](../../src/adr_0071_host_environments/bindings.rs)
  for each service across methods and targets. Only the selected operation
  and target determine the grant.
- [Provider selection](../../src/adr_0071_host_environments/mod.rs) uses
  `files` and `selected` to pull in related declarations. `validate` limits
  operations to trusted scopes. `requests` adds requirements such as close
  after connect. `validate_bindings` walks calls from package functions,
  checks target bindings and invokes [admission](../../src/adr_0074_trusted_declarations.rs).
  Admission checks the target, schema, revision and digest of bindings
  and provider inputs against `provider.toml`, `wasi.toml` or `chip_a.toml`.
  Package resolution cannot add a provider.
- `dependencies` lists named references in Alunan declarations and
  same-file private helpers. Shared provider symbols can list both paths.
  For compiler-defined items follow the Rust source location. The table
  omits implicit operations such as indexing and bounds checks.
- `destination` proposes a language primitive for built-in semantics, a
  narrow intrinsic for operations that need compiler or provider access,
  or an explicit package for ordinary code. Among the 250 paths the
  proposals are 14 language, 85 intrinsic and 151 package. For an
  unsupported spelling the proposal applies to the underlying facility.
  A package can still need a new intrinsic before extraction. For example,
  `walkTree` currently needs trusted access to the directory cursor.

## Caller evidence

The generator searches the 890 tracked `.alu` files, including negative
fixtures and provider sources. It skips comments and literals, recognizes
qualified names, simple imports, groups, aliases and globs, and counts
same-line call syntax for local function names. It records distinct call
lines or the first other reference per file. `use@` marks a named import
with no detected use. A dash means no match.

The search treats each file as one scope. Shadowing and reused names can
produce false matches. Module aliases, re-exports, callback values,
method dispatch and calls split across lines can hide users. Embedded
examples in Rust, prose, generated code and downstream projects are
outside the search. These edges establish neither reachability nor a
complete list of linked services.

At the recorded revision, the WebSocket handshake and the standalone
codec test used `core::encoding::base64`. The [migration](../adr/1101-base64-package.md)
moved the encoding cases into a [package caller](../../examples/base64/tests/caller/src/main.alu).
The [encoder](../../examples/base64/src/lib.alu) uses caller storage.
The private `digit` helper accounts for the `bitAnd` dependency.
