# 0195. Prove a sequence of calls to counting loops

Accepted for [automatic totality](0180-automatic-totality.md).

## Question

If `count` returns the starting value for `reach`, can the proof
detect that only the second loop stops making progress?

```sh
rg -n 'fn countThenReach|fn count\(|fn reach\(' tests/programs/obligations.alu
target/debug/alunan prove-lean --item countThenReach tests/programs/obligations.alu
rg -n 'Invocation|ExitProof|validResult' src/adr_0110_verification/obligations
```

Find `call1` in the generated proof. The first call's result occupies
a slot in the caller and supplies the second call's starting value.
Follow the false guard in the first induction to the application of
`call1`.

## Decision

When direct calls start a straight-line block, generate a lemma for
each later call. Quantify over the earlier scalar results with their
target bounds. Keep each result in the [suspended frame](0192-loop-callers.md)
and pass it to the next helper if the graph uses that slot as an
argument. Prove the later lemmas first. A normal return and an early
search hit must both establish the next lemma.

This keeps one induction per call site even when earlier searches have
multiple exits. It loses relations between earlier results. The proof
of `twoCounts` establishes a valid Boolean result, without claiming
that the comparison returns true. A series can call loops directly.
An enclosing chain of single-call wrappers can lead to the series.
[Conditional calls](0199-conditional-loop-calls.md) cover a comparison
between calls.

## Check

Run `python3 -Bu tests/obligations.py`. Prove `twoCounts` and both
searches in `bothSearches`. Set each increment in `countThenReach`
to zero in turn. Lean must reject each proof. See 0199 for `branchAfterCall`.
