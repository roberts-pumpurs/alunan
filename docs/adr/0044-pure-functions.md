# 0044. Use ordinary functions to express numeric bounds

Status: Accepted

## Context

Can grep copy a complete chunk into a smaller scratch buffer? Does
the program compute a minimum each time it copies? For the example
below, run this search.

```sh
rg -n 'fn min|AtMost\(min|fn copyPrefix|if n <= min|type CopyCount' docs/adr/0044-pure-functions.md
```

A call inside a type adds no runtime work. A call in a guard runs
as ordinary code. A reader must follow `AtMost` and the result type
of `min` to see which counts fit. The [pilot](../../examples/grep.alu)
already uses a function in a type. Search for `validPattern` to find
both the condition on `SearchPattern` and the explicit check in `main`.

## Decision

Extend the [rules for predicates](0034-general-refinements.md) to
ordinary functions returning a number. Start with `usize` inputs and
results in [refinement aliases](0043-refinement-aliases.md). Use one
function declaration for code and types. Add no keyword or proof syntax.

```text
fn min(a: usize, b: usize)
    -> { m: usize | m <= a && m <= b && (m == a || m == b) } {
    if a <= b { a } else { b }
}

fn copyPrefix(src: Bytes, dst: &mut [u8], n: AtMost(min(src.len(), dst.len())))
    -> Unit
```

The compiler checks the body of `min` against its signature. When
checking a caller with unknown lengths, it uses the signature.
If `min` only declared `-> usize`, callers could rely on equal answers
for equal arguments but could infer no ordering from the name. The
[copy experiment](../research/pure-functions.md) shows why the
contract needs both parts.

- Inside `copyPrefix`, the first two comparisons guarantee that `n`
  fits both slices. A loop with `i < n` can read and write at `i`.
- At the call, the last clause guarantees that the result equals one
  input. If `n` fits both, it must fit whichever input `min` returns.
  Without that clause, returning zero would satisfy the contract.

Here are two alternative guards for the same call. Assume `src`,
`dst` and `n` are already in scope.

```text
if n <= src.len() && n <= dst.len() {
    copyPrefix(src, dst, n)
}
```

```text
if n <= min(src.len(), dst.len()) {
    copyPrefix(src, dst, n)
}
```

Both should compile. The second guard directly establishes the
required condition. The compiler can reuse it while the arguments
stay the same. Neither call needs an extra test.

For this particular API, prefer the direct alias below. A reader can
see both obligations in one definition. Use `min` when a helper
already computes that value or several APIs share its contract.

```text
type CopyCount(a: usize, b: usize) = { n: usize | n <= a && n <= b }
```

## Which calls qualify?

1. Check the function and its callees. They must return the same
   answer for the same inputs, terminate for every permitted input
   and have no observable effects. Omitting [`needs`](0007-explicit-effects.md)
   still permits a local handler. For the first
   numeric helpers, accept straight-line code, branches and calls
   to other checked helpers. Defer recursion, loops, handlers and
   foreign calls in those helpers. Existing Boolean predicates such
   as `validPattern` still need their own termination checks.
   A function declaring [`Stall`](0045-termination.md) cannot
   appear in a bound. A function returning [`Never`](0046-never.md) cannot
   supply a value for a bound either.
2. Check argument requirements even in a type. For example, a helper
   computing `len - 1` on a positive length cannot appear in a bound
   for an arbitrary slice. Require evidence that the length is
   positive. Apply the same [arithmetic rules](0041-indexing-and-arithmetic.md)
   as in ordinary code. Reject circular dependencies between a
   function's promised result and its own verification.
3. For dynamic arguments, use the resolved function, its type
   arguments and the values at the call. Equal inputs to that
   function give equal results. Preserve [policy identities](0035-library-policies.md).
   Never infer that two functions agree because their signatures
   look alike. If the contract is too weak, report the missing fact
   and both source locations. Add no hidden runtime check.
4. For fully known arguments, the [checked interpreter](0036-compiler-architecture.md)
   can evaluate a qualifying call within the existing work limit.
   If evaluation runs out of steps, the contract may still suffice.
   Distinguish an inconclusive check from a demonstrated violation
   and reject either. The separate
   [`comptime` proposal](0003-compile-time-evaluation.md) would require
   an actual value to embed in a program.
5. [Track dependencies](0037-incremental-compilation.md) on the checked
   eligibility and contract for symbolic calls. Track the bodies read
   during concrete evaluation too. Always recheck an edited body.
   A change that breaks termination can invalidate use in a type
   even when the signature stays the same.

## Checks for the prototype

- With source length 8 and destination length 3, accept counts 0
  and 3. Reject 4. Swap the lengths and repeat. For an empty slice
  accept only 0. Check both guard forms.
- Remove the last clause of `min`. The two independent bounds no
  longer suffice at the call. The guard using `min` still works.
  With the original contract, reject an implementation returning 0.
- Reject a helper that reads input through a handler, suspends or
  calls itself forever. Point to the dependency that prevents its
  use in a type. Check a helper with a positive input requirement
  inside a bound on a possibly empty slice.
- Inspect generated C for a copy justified by the two separate
  bounds. Expect no call to `min`. Edit the body to an equivalent
  implementation, then to a nonterminating one. Compare cached and
  clean builds for both symbolic and literal arguments.

## Compiler checks

Does the [copy](../../tests/programs/pure-bounds.alu) run `min`?

```sh
rg -n 'min\(|fn copyPrefix|if n <=' tests/programs/pure-bounds.alu
target/debug/alunan dump-ir tests/programs/pure-bounds.alu
target/debug/alunan dump-c tests/programs/pure-bounds.alu
cargo test --locked pure_bounds
```

The two length checks suffice. The graph has no `call min`, and the C
backend omits the unused function. With the [weaker contract](../../tests/programs/weak-bound.alu),
the compiler points to the count at the call and the required comparison.
Changing the guard to `n <= min(src.len(), dst.len())` restores the proof
and adds one executable call.

The [eligibility check](../../src/adr_0044_pure_functions.rs) follows
both calls in code and calls in numeric alias arguments. The compiler
checks helper inputs before assuming a parameter bound. For example,
[this use of last](../../tests/programs/partial-bound.alu) fails until
the caller guarantees a nonempty slice.

The [solver](../../src/adr_0061_constraint_checking.rs) remembers the
last arguments and result at each call site for a helper mentioned in
a bound. Equal arguments imply equal answers only for the same resolved
function. An assignment can change the next answer. A repeated site in
a loop can displace an earlier observation, so some true equalities may
remain unproved. Neither engine stores this history.

One function can expand at most 4,096 helper calls in its contracts.
This provisional limit bounds repeated expansion of nested contracts
even when the dependency graph has no cycles. The compiler reports an
inconclusive check if it runs out.

### Known inputs

```sh
target/debug/alunan check tests/programs/literal-bound.alu --trace
cargo test --locked literal_bounds
```

The [example](../../tests/programs/literal-bound.alu) uses `room(8)`
twice. The compiler checks the helpers in dependency order. A bounded
run of the [interpreter](../../src/adr_0036_compiler_architecture/interpret.rs)
computes 3 for the type. The other call stays in executable code.
Editing `oneLess` to return zero changes the answer and invalidates the
proof in `main`. Both a clean check and a warm check reject the count.
The compiler recomputes concrete answers before looking up proofs.

The compiler follows constants and known lengths through copies and branches.
It attempts scalar operations and direct calls with checked arithmetic.
It still proves each input requirement, including the positive length
in [this rejected call](../../tests/programs/literal-underflow.alu).
It cannot access host services or allocate guest storage.

Each caller has a provisional allowance of 4,096 steps. The interpreter
charges one per frame slot, instruction and block exit. It limits call
depth to 31 active helper frames. These limits bound work
on acyclic graphs where each function calls its predecessor twice.
If evaluation stops, the solver can still use the contract. If that
proof fails, the diagnostic identifies an exhausted evaluation budget.

### Inputs after a branch

In [joined-bound.alu](../../tests/programs/joined-bound.alu), both
`3 + 1` and `5 - 1` supply four. A separate `match` selects different
bytes with the same length. Each `room` call in a type gets four and
returns three. The program still prints different bytes for the two
choices.

The [input analysis](../../src/adr_0044_pure_functions/inputs.rs)
keeps a number or length at a join only when every incoming edge
agrees. It revisits a loop until its inputs stop changing. Only then
can the interpreter spend the evaluation budget on a concrete call.
The arithmetic checker still proves the source additions and
subtractions fit.

Run `cargo test --locked joined_bound`. Shortening either literal,
changing one arm or editing the body of `room` invalidates the proof.
A [loop assignment](../../tests/programs/joined-bound-stale.alu)
or a [handler write](../../tests/programs/joined-bound-handler.alu)
also removes the fact. No call to `room` survives in generated C.
