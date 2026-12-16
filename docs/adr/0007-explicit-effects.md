# 0007. Declare effects on public and private functions

Status: Accepted

## Context

An agent reviewing the grep matcher should be able to tell from its
signature whether it can write to the terminal or allocate memory. If the
compiler inferred a private helper's effects from its body, adding a debug
write could change what the helper requires without changing its signature.

## Decision

Every function declares the effects it can pass on to its caller. The same
rule applies to public and private functions. Omitting `needs` declares an
empty effect set.

```text
fn matches(line: Bytes, pattern: Bytes) -> Bool
fn report(line: Bytes, pattern: Bytes) -> Result<Unit, WriteError> needs Output
```

The compiler computes the effects required by the body and checks them
against the declaration. If `matches` calls `report` without handling
`Output`, reject the call and identify the missing effect. Follow
[ADR 0057](0057-contract-diagnostics.md) when explaining the error.
Only a source edit can change the contract.

A function can still [handle a service locally](0001-typed-effects.md).
For example, a test with no `needs` clause can run `report` with the
`BrokenPipe` handler because that handler needs no effects. A handler
that grows a list would leave [`Alloc`](0004-allocation.md) visible to
the caller.

## Reading and searching the code

A text search for `Output` finds functions that declare it by name.
For a generic function such as [`scan<E>`](0001-typed-effects.md), the
signature says `needs Input, Stall, E`. To know whether a particular call can
print, follow the callback passed at that call. The compiler can infer
the value of `E` because the signature explicitly says where it comes from.

## Checks for the prototype

1. Add an unhandled write to a private matcher. Reject it at the write
   even if every caller already declares `Output`. Repeat with a public matcher.
2. Pass a printer to `scan` inside a function declaring only `Input, Stall`.
   Report the missing `Output` at the call. Accept a counter in its place.

## Public functions across files

To find the writer in the [three-file example](../../tests/programs/source-import.alu),
start with the call to `reportLine`. Follow the import to
[output.alu](../../tests/programs/support/output.alu). Its `pub fn`
declares `needs Stdout`. Both matchers in
[rules.alu](../../tests/programs/support/rules.alu) promise an empty
effect set. Search for the declarations with this command.

```sh
rg -n 'import |fn (reportLine|selected|startsWithA)|needs Stdout' tests/programs/source-import.alu tests/programs/support
```

A file can call its own functions and the public functions of files
it imports directly. The rule also covers passing a named callback
and using a helper in a refinement. A private implementation can
change without giving its callers permission to name the helper.
[Calling the private matcher](../../tests/programs/source-import-private.alu)
reports the call and its declaration in their respective files.

The prototype uses `import "rules.alu";` and `pub fn`. Resolve the
path relative to the importing file. Use file and directory names
made of ASCII letters, digits, dots, underscores or hyphens. The
path must end in `.alu`. Absolute paths and parent components fail.
Files have no top-level execution. Two imports of the same file,
including a cycle, contribute one set of declarations. Recursive
calls still need a [termination check](0045-termination.md).

All top-level names must be distinct across the program. Free functions and
struct fields are private to the defining file unless marked `pub`.
See [retry handles](0019-cleanup-ownership.md#private-fields-on-retry-handles)
for a struct with a public ticket number and private storage.
Types, methods, handlers and effects share a single namespace. Only the root file can define
[the command entry](0072-program-entry-points.md) named `main`.

Run `cargo test --locked source_import`. The tests add a dead write
to each matcher, change the public contract and remove a file.
They compare clean and cached results after edits that preserve
both file size and modification time.
