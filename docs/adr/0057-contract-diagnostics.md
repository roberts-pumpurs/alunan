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

Run one command locally and in CI.

```sh
alunan check
```

Apply the [compiler's checks](0036-compiler-architecture.md) to the
saved program. Include types, effects, ownership, borrowing, cleanup,
termination and refinements by default. Check every function in the project,
including helpers without callers. A failed or unproved requirement
makes the command fail. No flags or Git history are required.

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

### When the signature changes

Check the body and every affected use against the current declaration.
Report each failing use and the fact it needs. [Reuse valid checks](0037-incremental-compilation.md)
so an edit to one helper need not repeat unrelated work. Deleting the
[cache](0038-cache-lifetime.md) must leave diagnostics and exit status
unchanged.

If the body, declaration and callers all agree, the check passes.
The compiler cannot recover an earlier promise that no longer appears
in the program. A caller that needs exactly four bytes can state that
requirement in an ordinary binding.

```text
let bytes: { b: &[u8] | b.len() == 4 } = prefix(buffer, 4)
```

The [contract experiment](../research/contract-check.md) shows why
this binding catches a mistake that `bytes[3]` alone would miss.

## Checks in the compiler

Run `cargo test --locked contract_diagnostics` and
`cargo test --locked incremental_edits_reject`. The latter changes
`i < pattern.len()` to `i <= pattern.len()` in the matcher. Both indices
can reach the end. The next increment runs only after both reads succeed.

Without those facts on outgoing edges, the solver spent 4.88 seconds
on the increment and exhausted the five-second function budget. With
them, it proved the increment safe in 10 ms on the same Mac. Both
index errors still appeared. To repeat the check, run the following
commands after `cargo build --locked`.

```sh
sed 's/i < pattern.len()/i <= pattern.len()/' examples/grep.alu > target/bad-index.alu
target/debug/alunan check target/bad-index.alu --trace
```

### Resolution errors

Run `cargo test --locked resolution_diagnostics`. In
[resolution-duplicates.alu](../../tests/programs/resolution-duplicates.alu),
both duplicates point to the first `read`. The same check flags two
reserved names. It stops before resolving types against ambiguous names.

Once names, types and effect declarations resolve, the compiler checks
each function signature and handler independently. The
[broken signatures](../../tests/programs/resolution-errors.alu) produce
four errors in source order. The handler error points to the operation
it must implement. The compiler waits for a complete signature table
before checking calls in the bodies. Compare the
[corrected program](../../tests/programs/resolution.alu).

### Alias errors

The [resolver](../../src/adr_0057_contract_diagnostics.rs) groups mutually
dependent aliases and checks prerequisites first. It reports one error
for each cycle and labels the references that form it. A failed
declaration blocks its dependents. An unrelated alias can still fail
in the same check. Type resolution precedes effect expansion because
an effect can take a type argument.

Run `cargo test --locked resolution_diagnostics`. The [type example](../../tests/programs/alias-errors.alu)
reports eight errors, including both bad fields, two cycles and an
unknown refinement parameter. Neither `Forward` nor `Chain` adds an
error for the missing type behind `View`. The [effect declarations](../../tests/programs/effect-alias-errors.alu)
report five errors. The [broken uses](../../tests/programs/alias-uses.alu)
mark five callers and the declaration of each alias. The [valid diamond](../../tests/programs/alias-diamond.alu)
requires one writer and prints `ready` once.

### Cost of resolving a group

The [comparison](../research/pilot/aliases.py) alternates two release
compilers on the same saved input. It measures the complete `run` command,
skips two warmups and takes the median of ten runs per compiler. For
the two valid cases it generates equal numbers of type and effect
aliases in forward chains. Both compilers printed `ok`.

| Input | Previous resolver at `304a88c` | Grouped resolver |
| --- | ---: | ---: |
| 200 aliases | 5.47 ms | 5.70 ms |
| 10,000 aliases | 20.11 ms | 17.26 ms |
| Invalid types | 1 error | 8 errors |
| Invalid effects | 1 error | 5 errors |

Use the grouped resolver for its diagnostics. These local runs show
no consistent speed advantage across input sizes. To repeat the
comparison, build both revisions in separate directories and run
the script from the newer checkout.

```sh
cargo build --release --locked
python3 docs/research/pilot/aliases.py ../previous/target/release/alunan target/release/alunan
```

## A prefix with a checked length

Search [prefix-contract.alu](../../tests/programs/prefix-contract.alu)
for `prefix(`. The result promises exactly `n` bytes. The local
annotation on `line` depends on that promise, as does the read at
`line[3]`. The example also checks one view with both a length
annotation and an ordinary predicate. The guard on `input` proves
`valid(saved)` because both names identify the same view.

[Returning an empty slice](../../tests/programs/prefix-contract-bad.alu)
fails at the return and labels the declared equality. The caller
still checks against that equality. [Changing the promise to an
upper bound](../../tests/programs/prefix-contract-weak.alu) leaves
the body valid but fails at the binding and at the index.

Run `cargo test --locked prefix_contract`. The two local length
annotations leave the generated C byte for byte identical to the
version without those annotations. Binding a stale view still fails
even if the new name has no later uses.

## Passing a wrapped record

[The invalid call](../../tests/programs/allocator-parameter-wrapped.alu)
passes `move result` where `forward` requires a `Row<A>`. Both types
mention the same record. Changing the allocator cannot turn a
`Result<Row<S>, OutOfMemory>` into a row. Report the two types at
the call and identify the parameter in the declaration.

The old diagnostic treated the second allocator in `forward<X, A>`
as an index into the caller's single allocator. Reordering the
parameters hid the crash. The compiler now names an allocator mismatch
only when substituting the identity makes the types equal.
[The valid caller](../../tests/programs/allocator-parameter.alu)
uses `?` to take the row before the call. Run
`cargo test --locked allocator_parameter` for both parameter orders.
