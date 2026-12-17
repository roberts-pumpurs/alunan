# 0030. Carry a caller's file scope through a generic helper

Status: Accepted

## Context

Can grep send a match to the audit log while promising to append
only to application logs? Search for `FsAppend<Logs>`, then follow
calls to `appendHit`. Look at the type of the file supplied at each
call. Searching only for `FsAppend<Audit>` misses a generic helper
whose signature says `FsAppend<S>`.

Give the two policies identical patterns to expose what the checker
has to distinguish.

```text
struct Logs implements PathPolicy {
    const pattern: Bytes = b"*/*.log"
}

struct Audit implements PathPolicy {
    const pattern: Bytes = b"*/*.log"
}
```

The [library policy rules](0035-library-policies.md) give these types
distinct identities. The host chooses each directory and can restrict
it further under the [file I/O rules](0029-scoped-io.md).

## Decision

Allow scope parameters on functions, types, effects and effect aliases.
Infer `S` from the supplied capability. Each occurrence of the same
parameter in one call must resolve to the same declared scope.
Overlapping or identical globs never convert one scope into another.
Check the function body against the operations available for every
valid choice of `S`.
Keep the path patterns themselves concrete. The caller supplies
an existing scope by passing the handle.

```text
fn appendHit<S>(file: &mut AppendFile<S>, data: &[u8])
    -> Result<Unit, WriteError> needs FsAppend<S> {
    file.append(data)
}
```

Suppose `app` has type `AppendFile<Logs>` and `audit` has type
`AppendFile<Audit>`. In a function declaring only `needs FsAppend<Logs>`,
try these calls separately.

```text
appendHit(&mut app, data)?      // Accept. S is Logs.
appendHit(&mut audit, data)?    // Reject. Requires FsAppend<Audit>.
```

Both arguments fit the helper. The second call exceeds the caller's
declared effects. Try this diagnostic.

```text
appendHit(&mut audit, data)?
          ^^^^^^^^^^
This file sets S to Audit. The call requires FsAppend<Audit>.
The enclosing function declares only FsAppend<Logs>.
```

A scope parameter varies the policy while the operation stays fixed.
An [effect parameter](0001-typed-effects.md) such as `E` can vary the
whole set of operations a callback performs. Keep `FsAppend<S>` when
the only intended operation is append. An implementation that opens
a second path would need both a directory capability and another effect.

## When two arguments must agree

A library may want both copies of a match to stay under one policy.
Use the same parameter twice.

```text
fn appendPair<S>(
    first: &mut AppendFile<S>,
    second: &mut AppendFile<S>,
    data: &[u8]
) -> Result<Unit, WriteError> needs FsAppend<S> {
    appendHit(first, data)?
    appendHit(second, data)
}
```

Passing `app` and `audit` fails even if the caller declares both effects.
The first argument requires `S = Logs` and the second requires
`S = Audit`. The two writes are sequential. A failure on the second
write leaves the first in place.

If the caller intends to write across policies, make that choice
visible in the signature. The body can stay the same.

```text
fn appendAcross<L, R>(
    first: &mut AppendFile<L>,
    second: &mut AppendFile<R>,
    data: &[u8]
) -> Result<Unit, WriteError> needs FsAppend<L>, FsAppend<R>
```

Independent parameters allow equal choices. With two `Logs` handles,
the required effect set contains `FsAppend<Logs>` once. The function
still makes two calls. Passing the same variable twice violates the
[exclusive borrow rule](0012-ownership.md) in both versions.

## A shared policy can cover different directories

The host could give two tenants different directories that both use
`Logs`. Then `appendPair` accepts a file from each tenant. Matching
`S` proves only that the policies agree. It cannot prove the same
directory, tenant or underlying file.

If a task must stay within one directory, give it one directory
capability and let it open both files through that value. For files
opened independently, [ADR 0031](0031-grant-identity.md) lets a
helper require both handles to come from one grant.

## Aliases, handlers and path checks

Allow the same substitution in an effect alias. An application can
keep the concrete name that callers already search for.

```text
effects AppendSession<S> = FsOpenAppend<S>, FsAppend<S>, FsClose<S>
effects LogWriter = AppendSession<Logs>
```

Substitute the scope and expand aliases before checking the caller.
Use `AppendSession<S>` for a helper that opens, appends and closes.
A handler borrowing an open file needs only the append effect.

```text
fn reportTo<S>(file: &mut AppendFile<S>, line: Bytes, pattern: Bytes)
    -> Result<Bool, WriteError> needs FsAppend<S> {
    handle report(line, pattern) with LogOutput(file)
}
```

Here `LogOutput` borrows the file and appends the line and its newline
without allocating. It satisfies the [pilot's `Output`](../../examples/grep.alu)
and passes `FsAppend<S>` to the caller. A helper that uses a callback
as well must include the callback's effects independently.

Keep path literals where the policy is concrete. For example, open
`b"api/hits.log"` through `AppendDir<Logs>` and lend the resulting
file to `reportTo`. The compiler can check the literal at that open.
A generic function with only `AppendDir<S>` has no concrete pattern
to check against. Pass an already open handle when the helper only
needs to append. If it opens an unchecked dynamic name, the host
must enforce the caller's grant and deny a mismatch.

## Checks for the prototype

I tested the argument rules with Rust 1.96.1. The model used
`AppendFile<S>` with a directory number, a write counter and
`PhantomData<S>`. Empty marker types represented `Logs` and `Audit`.
It tested no filesystem operations or Alunan effect checks.

| Edit | Rust result |
| --- | --- |
| Give the one-parameter helper two `Logs` handles with different directory numbers | Accepted |
| Replace the second handle with `Audit` | Rejected with E0308 |
| Use independent parameters with either combination | Accepted |
| Borrow the same handle twice in one call | Rejected with E0499 |
| Make the inner append helper require `Logs` while its caller stays generic | Rejected with E0308 |

In Alunan, also reject `reportTo` on an audit file inside a function
declaring only `LogWriter`. Repeat through a generic callback. Check
that an in-memory handler can still satisfy `Output` without any file
effects. A failed runtime name check must leave the file unopened.

## Borrowed handles in the compiler

In [append-scopes.alu](../../tests/programs/append-scopes.alu),
`send<B, A>` passes the first file through `reportTo`, `LogOutput`
and `appendHit`. The first file fixes `A` even though `B` appears
first in the declaration. Each function and handler must declare
the effect for its own parameter. The checker substitutes the
caller's policies at each call and handler installation.

[Requiring one policy](../../tests/programs/append-scopes-mixed.alu)
rejects the second file and labels the first argument that fixed
the policy. Passing two distinct handles under the same policy works.
They can refer to different directories.

Run `cargo test --locked generic_scopes`. The tests cover 32 combinations
of policies, permissions and repeated parameters. The interpreter and
native code route the two writes to separate host writers. A failure
on the first prevents the second. The native backend emits one body
per helper. The host chooses each writer in command parameter order.

## Forwarding a writer

[callback-files.alu](../../tests/programs/callback-files.alu) passes
`publish` to `relay`, which passes it to `send`. Search for
`FsAppend<X>` to see which parameter `publish` can write through.
At the call in `main`, `X` becomes `Logs`. Receiving the second
handle gives `publish` no permission to append through it.

The compiler checks the file positions when the helper calls the
callback and again when it forwards the callback. [Swapping the
arguments](../../tests/programs/callback-files-swapped.alu) fails in
`relay`, even if nobody calls it. The diagnostic points to both
callback types. Run `cargo test --locked callback_files` for the
two declaration orders, both destinations and failures on either writer.

## Returning an opened file

In [open-generic.alu](../../tests/programs/open-generic.alu),
`openLog` takes `&AppendDir<S>` and returns
`Result<AppendFile<S>, OpenError>`. Follow the success value through
`acquire` and `record` to `writeAndClose`. The last call takes the
owner and needs both append and close permissions. A failed open
skips both operations. [Mixing two policies](../../tests/programs/open-mixed.alu)
fails even if the caller has both close permissions.

[open-callback.alu](../../tests/programs/open-callback.alu) passes
`openLog` through two helpers and passes `writeAndClose` as a separate
callback. Search for `needs F` and follow each callback argument to
find which permission the caller needs. The two functions use separate
effect parameters even though both spell them `F`.

The compiler checks the generic body first. When a call supplies a
concrete directory, the [resolver](../../src/adr_0036_compiler_architecture/resolve/instances.rs)
checks one body per combination of directory policies. This lets a
literal fail under `Audit` and pass under `Logs` at the same open.
The extra bodies cost compile time. The native directory holds only
the host context and open function. A writer needs no path pattern.

Run `cargo test --locked generic_directory`. Both execution paths
exercise the five outcomes from [ADR 0029](0029-scoped-io.md).
The native tests count one match on a dynamic name and zero on a
literal. A policy edit behind a forwarded callback produces the
same diagnostic with and without saved proofs.

## Files in generic structs

Who closes the file in [file-record.alu](../../tests/programs/file-record.alu)?
Search for `move owner`, `move job` and `AppendFile.close`. The open
succeeds before `pack` builds a `Session<S>`. Moving that session into
a `Job<S>` transfers the obligation. Removing `count` leaves the file
in `rest`. Only the last split gives `finishJob` the file to close.
A failed append still reaches that close.

In [the callback version](../../tests/programs/file-record-grant.alu),
`Job<S, G>`, `Session<S, G>` and `AppendFile<S, G>` carry the same
two parameters. Borrowing the open result to inspect the count leaves
the obligation with the result. Follow `save` back to `finishJob` at
the call site to find the append and close permissions.

Nested file owners share one policy and one optional grant. A struct
with [two direct append files](0283-record-grants.md) can give each
field its own policy and grant. Search for `pack` and `deliver` in
[record-grants.alu](../../tests/programs/record-grants.alu). After the
first split, `rest` retains the first file's grant. A remainder with
no files drops all file parameters. A struct still cannot combine
file ownership with an allocator.

Run `cargo test --locked file_record`. The host records opens, bytes
and close attempts on success and each failure path. The checker
rejects a [lost file](../../tests/programs/file-record-leak.alu)
and [a policy change](../../tests/programs/file-record-mixed.alu)
even when the two policies accept the same names.
