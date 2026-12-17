# Rust 1.99.1 library inventory

The [Wave 9 inventory](../post-wave-6.md#wave-9-keep-the-base-small-and-ship-external-packages)
counts documented public paths in `core`, `alloc` and `std` from
[Rust 1.99.1](https://github.com/rust-lang/rust/commit/58cf8f9c35b355199727627d07ae34a4e2846d67).
The installed documentation covers several targets, including architectures
other than the host, `aarch64-apple-darwin`.

| Crate root | Modules below root | Declaration paths | Of which below `arch` |
| --- | ---: | ---: | ---: |
| [core](https://doc.rust-lang.org/1.99.1/core/) | 125 | 33,245 | 31,237 |
| [alloc](https://doc.rust-lang.org/1.99.1/alloc/) | 24 | 270 | 0 |
| [std](https://doc.rust-lang.org/1.99.1/std/) | 177 | 33,891 | 31,237 |
| All 3 roots | 326 | 67,406 | 62,474 |

[The `std::arch` module](https://github.com/rust-lang/rust/blob/58cf8f9c35b355199727627d07ae34a4e2846d67/library/std/src/lib.rs#L710)
re-exports `core::arch::*`. Each item in a submodule of `core::arch`
therefore contributes two paths. The remaining 4,932 paths include
items directly in `arch`, such as `core::arch::asm`. The total cannot
tell you how many distinct implementations exist or how many paths a
specific target supports.

## Counting rules

The [script](../../scripts/library-inventory/rust.py) reads rustdoc's
item tables in each module's `index.html`. It counts parents and leaves,
including modules with no direct declarations. Roots contribute their
declarations but sit outside the module count.

- Count one spelling per module for types, traits, aliases, free functions,
  constants and macros, including derive and attribute macros. A trait and
  its derive macro can share a path. A module and a macro with the same
  name count once in each category.
- Follow glob re-exports. Count named re-exports under the exported name,
  including [`alloc::collections::BTreeMap`](https://github.com/rust-lang/rust/blob/58cf8f9c35b355199727627d07ae34a4e2846d67/library/alloc/src/collections/mod.rs#L47).
  Count the [self-re-export](https://github.com/rust-lang/rust/blob/58cf8f9c35b355199727627d07ae34a4e2846d67/library/core/src/offload/mod.rs#L5)
  `core::offload::offload` once as a module and stop at that alias.
- Include deprecated, experimental and target-specific entries. Omit
  private and hidden items, primitive and keyword pages, built-in attribute
  documentation, fields, variants and associated items. For example,
  [`core::option::Option`](https://github.com/rust-lang/rust/blob/58cf8f9c35b355199727627d07ae34a4e2846d67/library/core/src/option.rs#L598)
  counts once there. Its `Some` variant and `map` method contribute nothing.

## Implicit dependencies in Rust 2024

The [Rust Reference](https://doc.rust-lang.org/1.99.1/reference/names/preludes.html)
specifies the automatic extern roots and selects the library prelude.
The script records those roots explicitly and expands the selected module
to count distinct unqualified names.

| Ordinary crate | Automatic extern roots | Library prelude | Names | Marked experimental only |
| --- | --- | --- | ---: | ---: |
| Default | 2, `core` and `std` | [std::prelude::rust_2024](https://github.com/rust-lang/rust/blob/58cf8f9c35b355199727627d07ae34a4e2846d67/library/std/src/prelude/mod.rs#L159-L173) | 108 | 17 |
| `#![no_std]` | 1, `core` | [core::prelude::rust_2024](https://github.com/rust-lang/rust/blob/58cf8f9c35b355199727627d07ae34a4e2846d67/library/core/src/prelude/mod.rs#L56-L72) | 94 | 17 |

Neither mode adds `alloc` automatically. The name count includes macros
and four imported variants, `Some`, `None`, `Ok` and `Err`. Rustdoc leaves
91 default and 77 `no_std` names unmarked. This distinction uses rustdoc's
experimental labels alone. It does not test whether a particular use compiles.

These counts exclude explicit imports, compiler flags, Cargo dependencies,
other preludes and transitive linkage. They assume an ordinary crate
without `no_implicit_prelude`. Keep the roots, prelude names and public
paths separate because the sets overlap.

## Reproduce the census

Run with Python 3.6 or later and the Rust 1.99.1 `rust-docs` component.
The script checks the release and commit in `version_info.html` and
depends on this release's HTML layout.

```sh
rustc -vV
html="$(rustc --print sysroot)/share/doc/rust/html"
script=scripts/library-inventory/rust.py
scratch=$(mktemp -d ./scripts/library-inventory/rust-scratch.XXXXXX)
python3 -B "$script" "$html" > "$scratch/first"
python3 -B "$script" "$html" > "$scratch/second"
cmp "$scratch/first" "$scratch/second"
diff -u docs/research/library-inventory-rust.txt "$scratch/first"
python3 -B "$script" "$html" --paths > "$scratch/paths"
grep -Fx 'declaration std::fs::read_to_string' "$scratch/paths"
```

The [manifest](library-inventory-rust.txt) lists the prelude names and
each module's declaration count. Each SHA-256 covers the sorted local
declaration names in UTF-8 with a newline after each name. Renaming
`std::fs::read_to_string` in a copy of `std/fs/index.html` changes the
`std::fs` digest even though the count stays at 33. A signature change
alone leaves the digest unchanged.
