# 0031. Check individual directory grants at compile time

Status: Accepted

## Context

Can grep accidentally append one customer's match to another customer's
log? Both directories use the [same `Logs` policy](0030-generic-scopes.md).
Search for `appendPair` and compare the two file parameters. A repeated
`S` answers the policy question. A repeated `G` also requires the
same grant. Follow the arguments back to the grant binding to see where
the files came from. The host still chooses which customer gets that grant.

## Decision

Give each grant binding a fresh compile-time identity, like an
[allocator scope](0027-allocator-identity.md). Keep the identity in
the types of the directory, the files opened through it and the
effects that act on them. Erase it before generating code. Reject a
call if the compiler cannot establish equality. Never insert an ID
comparison, directory lookup or fallback branch to settle a type error.

```text
fn appendPair<S, G>(
    first: &mut AppendFile<S, G>,
    second: &mut AppendFile<S, G>,
    data: &[u8]
) -> Result<Unit, WriteError> needs FsAppend<S, G> {
    first.append(data)?;
    second.append(data)
}
```

Assume `hits` and `errors` came from grant `A` and `other` came from
grant `B`. Each has policy `Logs`. The caller owns all three files.
Try each call separately.

```text
appendPair(&mut hits, &mut errors, data)?  // Accept. Both have A.
appendPair(&mut hits, &mut other, data)?   // Reject. Expected A, found B.
```

The second call fails even if the caller is allowed to write through
both grants. A grant identifies one source of authority. Separate
grants can point to the same directory. Files from one grant can
refer to different files. The check proves neither filesystem identity
nor the ownership of the bytes being logged.

## Where the identity starts

Use a block like an allocator scope. Here `logs` is a capability
the host already supplied. The binding borrows it.

```text
with grant(logs) as dir<G> {
    writeReport(dir, data)
}
```

One entry introduces one fresh `G`. Opening two files through `dir`
preserves it. Moving a file, borrowing it or passing it through a
generic helper preserves it too. A second entry gets a fresh identity
even if the program uses the same variable again. Bind once and pass
the bound directory when the relationship matters.

```text
fn openLog<S, G>(dir: &AppendDir<S, G>, name: &[u8])
    -> Result<AppendFile<S, G>, OpenError> needs FsOpenAppend<S, G> {
    dir.openAppend(name)
}
```

A helper can return a file to its caller inside the binding. Enforce
[explicit cleanup](0014-explicit-cleanup.md) on every exit. Reject
escape through a result, stored callback or outer variable, even
when a shorter type spelling hides the grant. Only a trusted grant
binding can introduce a fresh identity. Code cannot assign a chosen
identity to an existing handle.

## Why put the grant on effects too?

Suppose a handler captures a second file under `Logs`. Giving both
parameters of `appendPair` the same grant constrains those arguments.
It says nothing about a captured file.

```text
fn reportTo<S, G>(file: &mut AppendFile<S, G>, line: Bytes, pattern: Bytes)
    -> Result<Bool, WriteError> needs FsAppend<S, G> {
    handle report(line, pattern) with LogOutput(file)
}
```

If `LogOutput` also writes through a captured grant `B`, its caller
needs that effect too. Reject the extra write under a promise limited
to `G`. As with [scoped I/O](0029-scoped-io.md), a handler cannot hide
an operation that reaches the host.

Keep the accepted short forms. `AppendFile<S>` leaves the grant
unspecified for that input. Two such inputs can come from different
grants. `FsAppend<S>` permits appends through any available grant for
policy `S`. When a local `G` goes out of scope, retain the policy-level
effect on the enclosing function.

This has a cost. A helper declaring only `FsAppend<S>` promises too
little for a caller restricted to `FsAppend<S, G>`. Give the helper a
grant parameter to preserve that precision. The compiler checks the
signature without inspecting the helper's body at each call.

## Which checks can disappear?

| Question | Where to answer it |
| --- | --- |
| Did both handles come from this grant? | Check the types. Reject an unknown relationship. |
| Does a literal match a known scope pattern? | Check at compile time. Skip repeating that pattern match for the same immutable name. |
| Does a command-line name match the policy? | Check it explicitly and reuse the result, or check it at the raw open. |
| Does the host permit this open under its current restrictions? | Enforce the grant and confinement at open time. |
| Must each append recheck the path? | Use the open handle. The write can still fail. |

Keep a reusable file open outside the match loop. If the caller
chooses a directory at runtime, make that choice once, then bind it
and open both files through the chosen grant. If the caller has
already selected two unrelated handles, the compiler cannot recover
a shared identity by inspecting their paths. Reject that call. An API
that deliberately accepts different grants can take independent
parameters.

[ADR 0032](0032-compile-time-enforcement.md) generalizes the rule for
erasing static checks. [ADR 0033](0033-checked-paths.md) lets a
caller carry a checked name through generic code before a file opens.

## Checks for the prototype

The [Rust experiment](../research/grant-identity.md) rejected mixed
grants. Its branded and plain functions shared one machine-code body.

1. Repeat the two calls above in Alunan. Mention both bindings in
   the rejection. Reject two independent bindings of the same host
   directory without consulting the filesystem.
2. Forward a handle through `openLog`. Accept it beside a sibling
   opened directly. Reject sending either file outside the binding.
3. Give the handler a second destination with the same policy and
   another grant. Reject the handler under `FsAppend<S, G>`. Accept
   a caller that explicitly allows both grants.
4. Compare generated code with a plain handle operation. Expect the
   same handle size and no grant ID loads, comparisons or branches.
   Count one open and zero path matches inside a loop of 100 appends.

## Compiler evidence

Run `cargo test --locked grant_identity`. The [pair](../../tests/programs/grant-pair.alu)
opens the first file through a helper and the second directly. The
[rejected call](../../tests/programs/grant-mixed.alu) binds the same
host directory twice. The diagnostic marks the argument that fixed
the expected grant and both bindings. A [handler](../../tests/programs/grant-handler-extra.alu)
that also writes through a second grant must declare both writes.

The interpreter and the sanitized native host use [the same expected
traces](../../tests/support/grants.rs). If the second open fails,
the first file closes. If either append fails, both files close.
A failed close consumes the owner. The [two-grant record](0283-record-grants.md)
uses the same path under two handles. Run `cargo test --locked record_grants`
to check the grant of each field after a split and the effect required
to close it.

The [loop](../../tests/programs/grant-loop.alu)
makes one open, 100 appends and one close. The compiler emits zero
path matcher calls for that literal. Removing the grant annotations
produces identical C after stripping source line comments.

Run `cargo test --locked generic_directory` for a [forwarded callback](../../tests/programs/grant-callback.alu)
that returns an owned file. The compiler rejects passing a qualified
directory to a helper that could return its file with the grant erased.
Declare the grant on the input and result to keep that relationship.
