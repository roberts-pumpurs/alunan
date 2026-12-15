# 0057. Check the body against the declared contract

Status: Accepted

## Context

An agent edits `prefix` and the length check fails. Should it change
the slice or the result type?

```sh
rg -n 'fn prefix|result\.len|prefix\(|bytes\[3\]' docs/adr/0057-contract-diagnostics.md
```

```text
fn prefix(buffer: &[u8], n: AtMost(buffer.len()))
    -> { result: &[u8] | result.len() == n } {
    &buffer[0..n]
}

// Here the caller knows buffer.len() >= 4.
let bytes = prefix(buffer, 4)
inspect(bytes[3])
```

The signature explains why the read is safe. Follow the
[alias](0043-refinement-aliases.md) to see which counts the caller
can pass. Read the body to check that it selects the first bytes.
Returning the last `n` bytes would also satisfy the length promise.

## Decision

Treat the declaration in source as the contract for public and
private calls. Infer facts inside the body. Under every input the
signature permits, each return must satisfy the declared result.
Accept a stronger result quietly. Callers can rely only on declared
guarantees, even if the compiler has the body available.

### When the body fails

Replace the slice with `&buffer[0..0]`. Reject the return even if
every current caller passes zero. Point to the conflicting expression
and the declaration.

```text
error: prefix returns a slice of length 0
    promised result.len() == n
    example: buffer.len() = 4, n = 3
```

Direct the repair to the implementation. Never offer to weaken a
result, restrict inputs or add effects just to make the body pass.
Apply the same rule to ownership, lifetimes, errors and effects
such as `Alloc` and `Stall`. Identify the operation that imposes the
requirement. If the checker cannot prove a requirement, reject the code
and [explain the missing fact](0034-general-refinements.md).
Only show a counterexample when the checker has established one.

### When the caller lacks a fact

Restore the original body and deliberately promise only
`result.len() <= n`. Reject `bytes[3]` at the read. The caller needs
at least four bytes. A local guard works if skipping the read is
acceptable. If the caller requires four bytes, the compiler may also
show that `prefix` satisfies `result.len() == n`. First prove the
stronger declaration on every return and check that it resolves the
caller's error. Keep suggestions optional. Their availability must
never affect acceptance.

This rule costs a declaration when several callers need the same
inferred fact. It keeps their dependency searchable and prevents
a private body edit from silently changing what callers can prove.

### Intentional changes

Edit the declaration in source to change the contract. Check the
body and affected callers against the new declaration. Report each
failing use and the fact it needs. A comparison with an earlier
revision can also identify the lost promise. Ordinary checking must
give the same answer [with an empty cache](0038-cache-lifetime.md).
The [comparison experiment](../research/contract-diff.md) explores
how to report changes even when every caller still checks.
