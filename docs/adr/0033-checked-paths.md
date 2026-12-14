# 0033. Carry a checked filename through generic code

Status: Proposed

## Context

Can a generic log writer accept an invalid filename? Search for
`ScopedPath` on its parameter. Follow the argument to a literal or
`.parse`, then find `scope Logs` for the pattern. To learn whether
an open will succeed, also follow the directory grant to the host.

One reason to keep the name is log rotation. A program can close
the old file and reopen the same name after rotation. The spelling
stays valid while the file behind that name changes. For ordinary
grep output, keep the same handle open across matches.

## Proposal

Start with an opaque borrowed value `ScopedPath<'p, S>`. It holds
the same bytes as `&'p [u8]` and promises that their spelling matches
scope `S`. Use the [Unix pattern rules](0029-scoped-io.md) for the
first experiment. Only checked constructors can produce a value.
Hide the fields and reject construction by cast or struct literal.

```text
scope Logs = paths("*/*.log")

let fixed: ScopedPath<Logs> = b"api/hits.log"
let chosen = ScopedPath<Logs>.parse(argv[1])?
```

The annotation on a byte literal requests a compile-time check.
Reject `b"api/hits.txt"` at that line. Reject assigning a runtime
byte slice to the same type without an explicit check. For input
such as `argv[1]`, use the same matcher in a fallible constructor.

```text
impl<'p, S> ScopedPath<'p, S> {
    fn parse(raw: &'p [u8]) -> Result<ScopedPath<'p, S>, PathError>
}
```

The examples infer the lifetime on local bindings. The parser borrows
the input, makes no allocation and performs no I/O. Failed spelling
checks return `PathError` before any attempt to open a file. The
[shared borrow](0024-permission-aliases.md) prevents editing or
refilling the bytes until the last use. A slice of those bytes needs
its own check since it can omit the suffix or a directory component.

### Opening through a grant

```text
fn openChecked<S, G>(
    dir: &AppendDir<S, G>,
    name: &ScopedPath<'_, S>
) -> Result<AppendFile<S, G>, OpenError> needs FsOpenAppend<S, G> {
    dir.openChecked(name)
}
```

The repeated `S` lets the generic helper reuse the spelling check
without knowing the pattern. Two declarations with identical globs
still have [distinct scopes](0030-generic-scopes.md). A checked
`Logs` name cannot silently become an `Audit` name.

Keep [`G`](0031-grant-identity.md) on the directory, effect and result.
The same name can be tried under two grants for `Logs`. Either host
open can deny access. The name proves nothing about links, existence,
permissions or which file will open. The returned handle carries no
borrow of the name. The caller must [close or transfer](0014-explicit-cleanup.md)
it on every path.

Keep the raw `openAppend` operation for a single open. A checked path
helps when the caller can validate a literal before passing it into
generic code or when several opens reuse one immutable name. Both
operations must enforce the current grant and filesystem confinement.

## How far should the compiler reason?

A refinement type describes the values of a base type that meet a
condition. In illustrative syntax, a positive integer could be
`{ n: usize | n > 0 }`. A checker that understands this condition
can reuse facts established by control flow.

```text
fn previous(n: { value: usize | value > 0 }) -> usize {
    n - 1
}

if count > 0 {
    let last = previous(count)
    inspect(last)
}
```

The branch establishes the condition for `previous`. No second check
is necessary. With a private wrapper, the caller would instead
construct a positive value once and pass it to `previous`. A wrapper
requires a visible constructor. A general refinement checker must
also define which facts it can infer, where they stop applying and
how to explain a failed proof.

For `ScopedPath`, trust the small matcher and use ordinary type and
borrow checks after construction. A bare boolean from an arbitrary
helper cannot convert bytes into a checked path. This keeps validation
searchable. The [Rust experiment](../research/checked-paths.md)
tests this approach and contrasts it with F* and Flux.

Before adding a general predicate language, try the same approach on
the [grep pattern](../../examples/grep.alu). Search for `pattern.len()`
in `main`. A `SearchPattern` constructor could enforce both a nonempty
pattern and the absence of a line feed. Keep `matches` usable on raw
bytes so the constructor can use it to find a forbidden line feed.

```text
fn search<A>(pattern: &SearchPattern<'_>, alloc: &mut Allocator<A>)
    -> Result<Bool, SearchError> needs Input, Output, Alloc<A>, Free<A>
```

The pilot already checks the pattern once. This change would let the
compiler catch a second caller that skips the check. It would also
give a reader one constructor to search for.
[ADR 0034](0034-general-refinements.md) explores how a caller could
prove the same condition with the existing guard.

## Checks for the prototype

1. Accept the fixed literal and reject a wrong suffix at compile time.
   Changing the policy must invalidate a cached literal check.
2. Pass a dynamic name through two helpers and reopen after rotation.
   Expect one spelling check and two host opens. An invalid name
   causes zero opens.
3. Reject mutation while the path is live. Accept refilling the source
   after the last path use, even if the opened file is still in use.
4. Reject a mismatched scope even with identical patterns. Accept the
   same checked name under another grant for the same scope and let
   that grant deny the open.
5. Compare the size and generated code for a plain byte view and a
   checked view. Expect no extra tag, copy of the bytes or matcher
   call on reuse.
