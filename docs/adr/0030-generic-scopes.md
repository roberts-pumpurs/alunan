# 0030. Carry a caller's file scope through a generic helper

Status: Proposed

## Context

Can grep send a match to the audit log while promising to append
only to application logs? Search for `FsAppend<Logs>`, then follow
calls to `appendHit`. Look at the type of the file supplied at each
call. Searching only for `FsAppend<Audit>` misses a generic helper
whose signature says `FsAppend<S>`.

Give the two policies identical patterns to expose what the checker
has to distinguish.

```text
scope Logs = paths("*/*.log")
scope Audit = paths("*/*.log")
```

[ADR 0029](0029-scoped-io.md) gives these declarations distinct
identities. The host chooses each directory and can restrict it further.

## Proposal

Let a function take a named scope as a generic argument. Infer `S`
from the file handle at the call site. Check the function body once
against the operations available for every valid choice of `S`.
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

If a task must stay within one directory, start by giving it one
directory capability and letting it open both files through that
value. For already open handles, a stronger design could add an
[allocator-style identity](0027-allocator-identity.md) for each grant.
A type such as `AppendFile<S, G>` could then require both handles to
come from grant `G`. That adds a parameter wherever the grant matters.
Defer it until we need this guarantee for independently supplied files.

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
A generic function with only `AppendDir<S>` has no pattern to check
against. For the prototype, treat names opened there as runtime checks
and report a mismatch as `OpenError.Denied`. Moving a literal into
that function loses the early diagnostic. Every open still enforces
the caller's actual grant.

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
