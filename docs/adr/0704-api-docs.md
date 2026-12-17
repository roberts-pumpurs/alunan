# 0704. Read public declarations with the installed compiler

## Question

Which effects does a recursive search need to visit a file? Which
effect lets the search read its contents?

```sh
rg -n 'walkTree|fn visit|fn orderedPaths|readInto|FsRead' examples/search/src/{paths,scanner}.alu
rg -n -A1 'pub fn walkTree|pub fn readInto' src/library/{walkDir,readInto}.alu
rg -n 'walkTree|readInto' src/adr_0070_core_by_default.rs
```

The [export table](../../src/adr_0070_core_by_default.rs) puts
`walkTree` in `std::fs::walk` and `readInto` in `std::fs`.
[Traversal](../../src/library/walkDir.alu) needs `FsList`, `FsInspect`,
`FsOpenRead`, `Stall` and the callback's effects `E`. Follow
[`visit`](../../examples/search/src/paths.alu) to see that this caller
chooses `Collect`. Its `Paths` handler needs allocation and release.
[Reading](../../src/library/readInto.alu) borrows both the file and
the destination mutably and needs `FsRead<S>` for that file's scope.

The executable embeds Alunan source. Searching its bytes finds the
declarations but leaves the reader to guess their import paths.

## Decision

Use `alunan doc --help` to find the library roots. A module lists
public paths in lexical order. Pass a path back to inspect one item.

```sh
alunan doc std
alunan doc std::fs
alunan doc std::fs::walk::walkTree
alunan doc std::fs::readInto
```

Each line starts with a public path and a tab. The next field
contains a declaration, `module` or `builtin`. The compiler uses
the same embedded sources and export tables as imports. It labels
entries without a public Alunan source declaration as `builtin`.
It omits function bodies and private fields. The installed compiler
can differ from a checkout on disk.

## Package callers

Can the issue client import the function that parses a version?

```sh
rg -n 'issue_api|decode\(' examples/issue-api/tests/caller/src/lib.alu
rg -n 'mod routes|pub use|pub fn decode|fn version' examples/issue-api/src/{lib,routes}.alu
cd examples/issue-api
alunan doc --locked issue_api
alunan doc --locked issue_api::decode
```

The [client](../../examples/issue-api/tests/caller/src/lib.alu)
imports `issue_api::decode`. The [library](../../examples/issue-api/src/lib.alu)
re-exports the function from the private `routes` module. The
[declaration](../../examples/issue-api/src/routes.alu) gives the
parameter types and the `Result<Route, RequestError>` return type.
Neither `routes` nor its helper `version` is public.

In the package or workspace directory, use the library's import
spelling. For a package named `my-api`, query `my_api`.
The compiler resolves public names in the module tree
and reads declarations at their original source positions. A public
alias can differ from the name at the declaration. For example,
search for `scanStatus` in [search](../../examples/search/src/lib.alu)
and follow the import to [`status`](../../examples/search/src/scanner.alu).

A signature keeps the names in scope at its definition. For example,
`search::orderedPaths` says `Descend`. Follow the import in
[`paths.alu`](../../examples/search/src/paths.alu) to find
`std::fs::walk::FsOpenRead`. A caller may use a different alias.

The command waits for the selected package's locked native check
before it prints an answer. This costs a check even for one item.
An invalid lock, a failed check or an inaccessible path gives no
declarations. The command refuses packages whose checks would launch
Cargo or an external proof tool. Skipping those checks would let
the command describe code that fails `alunan check --locked`.

## Checks

```sh
cargo test --locked --test doc_cli --test api_docs
cargo test --locked --bin alunan -- adr_0704 adr_0067_modules::docs
```

The [command tests](../../tests/doc_cli.rs) start with an empty
directory and no tools on the search path. The
[package tests](../../tests/api_docs.rs) check the re-export and
reject private paths, malformed locks and stale locks.
