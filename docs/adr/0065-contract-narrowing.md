# 0065. Suggest narrower effect declarations

Status: Proposed

## Context

Can a log writer start opening a second file without changing its
signature? Search for the writer and its [effect alias](0033-checked-paths.md).

```sh
rg -n 'fn writeLog|effects AppendSession|needs AppendSession|FsAppend<' docs/adr/{0033,0065}-*.md
```

```text
fn writeLog<S: PathPolicy, G>(file: &mut AppendFile<S, G>, data: Bytes)
    -> Result<Unit, WriteError> needs AppendSession<S, G> {
    file.append(data)
}
```

The alias permits opening, appending and closing. The body only appends.
The borrowed file gives the helper no directory to open another file
through. A reader still has to follow the available capabilities,
including any captured by a handler, to rule out another open. With
`needs FsAppend<S, G>` the signature alone rules it out.

[ADR 0057](0057-contract-diagnostics.md) accepts a stronger result quietly
and permits a suggestion when a caller needs the stronger promise.
A caller can already allow the whole session and still benefit from
knowing that the writer needs less authority.

## Decision

Have `alunan check` offer a nonfatal hint when it proves that a public
or private function can declare a strictly smaller set of effects.
Offer it even when every caller passes. Keep the
[written declaration](0007-explicit-effects.md) authoritative until
the author edits it. Never rewrite a signature during checking.

```text
hint: writeLog only needs FsAppend<S, G>
  declared here: needs AppendSession<S, G>
  required by: file.append(data)
  unused: FsOpenAppend<S, G>, FsClose<S, G>
  suggested edit: replace this needs clause with needs FsAppend<S, G>
```

Change this use of the alias. Editing the alias itself would change
the contract of [record](0033-checked-paths.md#what-a-writer-must-declare),
which opens and closes its own file. If no effects remain, suggest
removing the clause. Suppress edits that only change spelling.

### How to prove the edit

1. Check the original body for every input and generic substitution its
   declaration permits. Collect the required effects and their source
   locations using the ordinary checker. Include cleanup, implicit
   operations, callbacks and the effects of installed handlers. Keep
   symbolic effect parameters when a callback can supply them.
2. Use each callee's declared contract. Expand aliases and substitute
   scope and grant parameters. Discharge locally handled requests under
   the [handler rules](0001-typed-effects.md). Retain every effect that
   can reach the caller on any checked path. Never remove an effect on
   the evidence of current call sites, test coverage or optimization.
3. Form the smallest set the checker can prove with those contracts
   and express with names visible in the signature. Remove redundant
   entries and preserve distinct grants. If the checker cannot prove
   a strict reduction, stay silent.
4. Check the proposed declaration in memory against the body and every
   affected project use, including function values, recursive calls,
   handlers and trait obligations. Offer the edit only if those checks
   pass. A recursive call cannot justify dropping its own requirement.
   Skip a suggestion that would require guessing an unavailable contract.

A broad helper can prevent a suggestion in its callers. Narrow that
helper first and run the check again. This costs an extra edit but
lets a reader trace each dependency through declarations in source.

### Scope and grant precision

[ADR 0031](0031-grant-identity.md) distinguishes a policy `S` from an
individual grant binding `G`. If the example declared `needs FsAppend<S>`,
suggest `needs FsAppend<S, G>` when every append uses the existing
`G`. This is a strict reduction even though the number of effects stays
the same. The broader spelling permits any available grant under `S`.

If a handler also appends through `H`, retain both identities when
expressible. If a local grant goes out of scope, retain the policy-level
effect required by ADR 0031. Never invent an equality between two grants,
merge policies with identical globs or infer that one glob contains another.

The hint changes what the function promises to request. It leaves the
capability, its owner and the host's decision unchanged. A helper that
needs only one file can borrow that file from its caller. Moving an open
out of the helper changes failure timing and cleanup responsibility.
That redesign requires an author decision.

### Which checks remain

Follow [ADR 0032](0032-compile-time-enforcement.md). Erase proven grant
relationships. A narrower effect adds no runtime tag, comparison or
branch. Check a literal against its known policy at compile time. Reuse
an explicit [dynamic path check](0033-checked-paths.md) while its bytes
remain immutable. The host still enforces confinement and current
authority at every open.

Keep the first suggestions confined to the `needs` clause. Changing
ownership, borrows, field permissions, input refinements or grant
relationships can change which calls are legal. For example, all
current callers passing files from the same directory cannot justify
requiring one shared grant in a function that accepts two independent
grants.

### When a check fails

If the body exceeds its declaration, point to the operation and the
conflicting contract. Never suggest adding permission to silence the
error. If a caller fails solely because a callee declares excess effects,
offer a proven reduction at the callee under ADR 0057. The saved program
still fails until the author changes it. Leave unrelated stronger
result guarantees quiet.

Apply the same [required checks](0058-tooling-defaults.md) before build
and run. Computing or displaying a hint must never change acceptance,
exit status or generated code.

## Checks for the prototype

1. Check the example without callers. Expect one hint and success.
   Accept the edit and expect no further hint. Leave the shared alias
   and the signature of `record` unchanged.
2. After narrowing, call a helper that needs FsOpenAppend through an
   available directory. Expect an error at the call even when all outer
   callers allow opens. Offer no permission increase.
3. Use a single grant G under a policy-wide declaration. Expect the
   grant-specific suggestion. Add a handler writing through H and reject
   a suggestion naming G alone. Repeat with a grant local to the body.
4. Install a memory handler, then one that grows a buffer. Preserve
   Alloc and Free whenever growth can replace storage. Keep a deferred
   close and a generic callback's effects in the candidate.
5. Give a caller only append permission and the writer the original
   session alias. Report the failing call and the verified edit at the
   writer. Recheck after the edit. The caller now passes.
6. Compare cold and warm checks. Require the same hints and errors.
   Inspect generated code for the grant-specific version. Expect no
   grant comparison and no extra path check.
