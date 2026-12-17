# 0199. Prove conditional calls to counting loops

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

Does an empty input reach the second search in `branchAfterCall`?
What checks the search when the other branch returns immediately?

```sh
rg -n 'branchAfterCall|chooseSearch' tests/programs/obligations.alu
target/debug/alunan prove-lean --item branchAfterCall tests/programs/obligations.alu
rg -n 'continuation|arm\{' src/adr_0110_verification/obligations
```

Find the comparison after the first call. Its true successor returns
immediately. The false successor starts the search proved in `arm2`.

## Decision

After a [sequence of calls](0195-repeated-loop-calls.md), execute the
comparison in the current frame. Split on the Boolean that Lean uses
to evaluate equality or ordering. For inequality reverse the cases of
the equality test. Prove both successors.

For a returning block without calls, execute through its return. When
a block starts with calls, generate a lemma for its entry. Keep the
original parameters and quantify over the other slots. Save the actual
block number and next instruction in each caller. This lets two arms
call the same helper with different arguments. A temporary from before
the branch may have any value, so the lemma cannot rely on its contents.

Totality alone allows both arms to return the same value or even to
swap places. Inspect the [machine path](../../verification/BranchChecks.lean)
to check which helper ran for a particular input.

## Check

Run `python3 -Bu tests/obligations.py`. Prove both functions, including
`chooseSearch` at wasm32 width. Check that empty input skips the search
and that a single byte enters it whether or not the byte is zero.
Swap the successors and require both the path check and the original
proof to fail. Check the source map and open fuel goal for `countDown`.
