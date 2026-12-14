# What can the compiler learn from a function in a type?

The [Alunan decision](../adr/0044-pure-functions.md) uses
`AtMost(min(src.len(), dst.len()))` to limit a copy. Two questions
matter. Is the call safe to use in a type? What can a caller learn
about its answer without reading the implementation?

## What other checkers require

[F*](https://fstar-lang.org/tutorial/book/part4/part4_computation_types_and_tot.html)
uses `Tot` for computations that terminate and have no observable
effects beyond their result. Its [divergence example](https://fstar-lang.org/tutorial/book/part4/part4_div.html)
shows why this matters. A function can promise an impossible result
and loop forever. Treating that promise as a fact about a value
would let the checker prove false statements. Alunan's [effect
rules](../adr/0007-explicit-effects.md) track I/O. The compiler also
needs to check termination.

[Stainless](https://epfl-lara.github.io/stainless/verification.html#preconditions)
checks each caller against the callee's input requirements.
[Verus](https://verus-lang.github.io/verus/guide/spec_vs_proof.html)
separates executable and specification functions. Its specification
functions can recommend a domain without requiring every caller
to prove membership. Alunan should enforce the same input requirement
inside a type as at an ordinary call. Otherwise `lastIndex(0)` could
appear in a type even though computing `0 - 1` would underflow.

## How much of the body should a caller see?

[LiquidHaskell's refinement reflection](https://arxiv.org/abs/1711.03842)
adds information about the implementation to the function's result
type. At a call, the checker can reason about the definition. This
can save the author of `min` from repeating the comparison in a
contract. A change to that comparison can then affect callers even
if the declared signature stays the same.

[Flux](https://flux-rs.github.io/flux/guide/specifications.html#spec-function-definitions)
provides separate specification functions. Its [guide to hiding definitions](https://flux-rs.github.io/flux/guide/specifications.html#hiding-and-revealing-function-definitions)
describes the solver cost of exposing complex bodies. A hidden
function still gives equal results for equal arguments. This is
enough for a guard and a later use of the same call.

[Dafny](https://dafny.org/dafny/DafnyRef/DafnyRef#sec-opaque) lets
the author hide a function body from callers with `opaque`. The
verifier checks the implementation against the declared result.
This lets us test which contracts suffice at each call.

## Copy experiment

I used [Dafny 4.11.0](https://github.com/dafny-lang/dafny/releases/tag/v4.11.0)
to check [a byte copy](pure-functions.dfy). The caller `FromBounds`
knows that the count fits each buffer. The caller `FromGuard` checks
the count against `Min` in executable code. Both call `CopyPrefix`,
whose own input contract mentions `Min`.

| What callers know about `Min(a, b)` | Copy body | Two separate bounds | Explicit guard using `Min` |
| --- | --- | --- | --- |
| The body is hidden. The result is a natural number. | Both indices unproved | Unproved | Accepted |
| The result is at most each input. | Accepted | Unproved | Accepted |
| It is also equal to one of the inputs. | Accepted | Accepted | Accepted |
| Callers can see the body with no result clauses. | Accepted | Accepted | Accepted |

The table records each check independently. The whole program needs
all three checks to succeed. The exact contract gave six verified
checks and zero errors. Replacing the return expression with zero
failed the final result clause. Requiring a positive first argument
failed at both the call inside the contract and the executable guard.
A recursive call on unchanged inputs failed termination checking.

In generated C#, `FromBounds` calls `CopyPrefix` directly. Only
`FromGuard` calls `Min`. The copy still has a loop and array accesses.
This experiment measures neither native bounds-check removal nor
Alunan compile time. Dafny uses unbounded natural numbers here.
Alunan must still check each machine-sized operation.

### An independent arithmetic check

On failing examples Dafny reported the unproved conditions and also
reported errors parsing counterexample models. I checked the two
implications directly in [Z3](minimum.smt2) using integer inequalities.
The script has no arrays, loops or quantifiers.

- Under the weaker contract, any allowed copy fits both slices.
- With lengths 8 and 3, count 3 fits. A result of 0 satisfies the
  weaker contract and excludes that copy. This is a counterexample
  to the contract's sufficiency. The actual minimum of 8 and 3 is 3.
- Requiring the result to equal either input makes the two conditions
  equivalent for all nonnegative lengths and counts.

## Reproduce

Run from the repository root with Dafny 4.11.0 and Z3 4.12.1. On
macOS the Dafny archive includes `z3/bin/z3-4.12.1`.

```sh
src=docs/research/pure-functions.dfy
out=$(mktemp -d)
dafny translate cs -o "$out/Copy.cs" "$src"
rg 'public static|__default.Min\(' "$out/Copy.cs"
sed '/ensures m ==/d' "$src" > "$out/weak.dfy"
sed '/ensures/d' "$src" > "$out/hidden.dfy"
sed '/ensures/d; s/opaque function/function/' "$src" > "$out/visible.dfy"
dafny verify "$out/visible.dfy"
dafny verify "$out/weak.dfy"
dafny verify "$out/hidden.dfy"
z3 docs/research/minimum.smt2
```

Expect verification failures for `weak` and `hidden`. The three Z3
answers are `unsat`, `sat` with the stated example, and `unsat`.
