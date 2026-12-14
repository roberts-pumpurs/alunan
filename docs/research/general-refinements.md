# Can grep prove that a line contains no match?

A Rust library can hide a constructor for a checked pattern. The
[checked path experiment](checked-paths.md) shows what that buys.
If the constructor calls a faulty search loop, the type checker
still accepts the result. Can we check the search loop too?

I translated [grep's matcher](../../examples/grep.alu) and the pattern
guard into [Dafny](grep.dfy). Its [subset types](https://dafny.org/dafny/DafnyRef/DafnyRef.html#sec-subset-types)
let a caller pass ordinary bytes where an API requires a property
of those bytes. The verifier checks the property at the call.

## Reproduce the experiment

Run [Dafny 4.11.0](https://github.com/dafny-lang/dafny/releases/tag/v4.11.0)
from the repository root.

```sh
dafny verify docs/research/grep.dfy docs/research/log-path.dfy
```

On Apple silicon the verifier reported `10 verified, 0 errors`.
Seven came from the grep model and three from the path model.
These counts refer to verification tasks. Each proof covers arbitrary
inputs satisfying its assumptions.

## A match at the last offset

Consider the byte sequence `b"ok\n"` and pattern `b"\n"`. The last possible
start is 2. Stopping before 2 loses the only match. In the pilot
this would let a forbidden pattern through the guard in `main`.

Search for `OccursAt`. It states that the pattern fits at a given
offset and that every corresponding byte agrees. `Contains` asks
whether any such offset exists. The contract on `Matches` equates
its Boolean answer with that definition. This checks both answers,
including the claim that no offset works when it returns false.

The outer loop rules out earlier starts. The inner loop records the
matching prefix. Dafny checks indexing and loop termination. The
model uses immutable byte sequences and mathematical integers.
It bounds the lengths by the largest unsigned 64-bit integer and
checks the subtraction and increments against that range. The
index bound also implies the sum `start + i` fits.

## Where the verifier needed help

`CheckPattern` promises that a valid pattern has at least one byte
and every byte differs from 10. Its implementation calls `Matches`
with a one-byte pattern. I had to supply a proof that a match at
offset `j` is equivalent to byte `j` being 10. The key step was
to use the match definition at index zero.

```dafny
if OccursAt(pattern, newline, j) {
  assert pattern[j + 0] == newline[0];
}
```

The `forall` block around this step proves the fact for every offset.
Removing the block left the program unchanged and the proof incomplete.
[Dafny's verification guide](https://dafny.org/dafny/VerificationOptimization/VerificationOptimization)
explains why a solver can need help choosing which index to try.
This is the cost I would test first in Alunan. An author may need
to explain a fact that a reader considers obvious.

`MainGuard` uses only the Boolean result and the contract of
`CheckPattern`. It passes the original bytes to `Valid`, which
requires a `SearchPattern`. The model uses a tagged result to expose
this boundary. Alunan's pilot can call `search` there directly.

## Edits I tried

Apply each edit separately and rerun the verifier.

| Edit | Result |
| --- | --- |
| Change `while start <=` to `while start <` | Dafny could not prove the contract at the final `return false`. |
| Keep that edit, remove the `ensures` clause on `Matches` and stop the file after that method | The faulty matcher passed the remaining checks, including bounds. |
| Change `while i <` to `while i <=` | Dafny flagged both reads. For equal one-byte inputs, the loop tries index 1. |
| Remove the `forall` block in `CheckPattern` | Dafny could not prove the return value satisfied the contract. |
| Remove the `if !ok` block in `MainGuard` | Dafny rejected the argument to `Valid` because it could not establish `SearchPattern`. |

On failing runs Dafny also reported a model parsing error. I traced the
examples above by hand. The verifier identified the failed
obligations but supplied no usable counterexample.

## Can we skip a second path scan?

The [path proof](log-path.dfy) uses the [Unix rule](../adr/0029-scoped-io.md)
for `*/*.log`. A component must be nonempty, cannot start with a dot
and cannot contain a slash or NUL. Given two such components,
`JoinLogPath` proves that the concatenation has the required spelling.
It supplies the directory length as the position of the slash.
Removing the condition on the stem failed verification. An empty
stem would produce a name like `api/.log`.

The proof concerns the byte sequence. A real writer must still show
that it produced exactly those bytes in a sufficiently large buffer.
Neither model measures runtime cost or verifies an Alunan compiler.
[ADR 0034](../adr/0034-general-refinements.md) proposes how to test
these claims in the pilot.
