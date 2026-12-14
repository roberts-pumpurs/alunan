# Can grep finish every read and still run forever?

Yes. The [pilot](../../examples/grep.alu) has a bound for one read.
It has no bound on the number of reads. The [termination rule](../adr/0045-termination.md)
makes that distinction visible to callers through `Diverge`.

## How other languages expose termination

[Koka](https://koka-lang.github.io/koka/doc/book.html#sec-effect-types)
infers a `div` effect for possible divergence. Its [Fibonacci example](https://koka-lang.github.io/koka/doc/book.html#sec-var)
shows the cost of conservative checking. The recursive version gets
`div`. The version using a bounded repetition gets a total type.
Alunan declares effects explicitly. The same limitation could force
a source edit in every caller.

[F*](https://fstar-lang.org/tutorial/book/part4/part4_div.html#the-dv-effect)
uses `Dv` to admit computations whose termination it cannot guarantee.
A total computation cannot depend on one of those calls. Otherwise
a function that loops forever could promise an impossible result
and the checker could use that promise in a proof.

[Idris 2](https://idris2.readthedocs.io/en/latest/updates/updates.html#totality-and-coverage)
requires coverage by default. Handling every input case still allows
a recursive call on the same input. Its [totality guide](https://idris2.readthedocs.io/en/latest/tutorial/theorems.html#totality-checking-issues)
warns that a checker can miss terminating programs and also documents
limitations in its implementation. Alunan should reject an unproved
requirement in a type and explain the missing evidence.

[Rust's `!`](https://doc.rust-lang.org/reference/types/never.html)
has no values. A function returning `!` cannot return normally. Grep
can return a result on EOF or error. Its result type still matters
even when an endless stream is possible.

## Experiment 1. Two loops over finite slices

```sh
uv run --script docs/research/indexing.py --termination
```

The [matcher checker](indexing.py) reads the actual `matches` function.
It keeps the [six safety checks](indexing.md) and adds one progress
check for each loop. It takes the counter on the left of the first
comparison in the loop guard. It remembers the counter on entry,
including through a nested loop, and asks Z3 whether a path back to
the test could leave the counter unchanged, decrease it or exceed
the unsigned maximum.

The unchanged matcher passed all eight checks. The inner counter
`i` can increase only finitely many times. Each completed outer
iteration increases `start`, which also has a finite maximum.
Returning early needs no increment. Resetting `i` for a new offset
is safe because the outer loop makes its own progress.

| In-memory edit | Safety | Progress | Input that repeats the same state |
| --- | --- | --- | --- |
| `i += 0` | All six pass | Inner loop fails | `matches(b"a", b"a")` keeps comparing equal bytes at offset zero. |
| `start += 0` | All six pass | Outer loop fails | `matches(b"a", b"b")` keeps retrying the mismatch at offset zero. |

These witnesses follow directly from the source. The checker treats
each comparison as capable of either outcome. It assumes fixed,
valid slices, a fixed finite unsigned maximum and terminating basic
operations. It handles this loop shape only. It does not check the
stream, general recursion or substring correctness.

## Experiment 2. A finite operation inside an endless loop

[Dafny infers a decreasing distance](https://dafny.org/dafny/OnlineTutorial/Termination)
for common loop guards. Its [`decreases *` rule](https://dafny.org/dafny/DafnyRef/DafnyRef#sec-decreases-clause)
allows a loop or compiled method to forgo a termination guarantee.
The permission propagates to callers.

In the [stream model](termination.dfy), `Read` returns one byte every
time. Its contract permits any count through 8,192. `ScanChunk` walks
one count. `CountDown` tests direct recursion separately. The model
uses natural numbers and performs no I/O.

[Dafny 4.11.0](https://github.com/dafny-lang/dafny/releases/tag/v4.11.0)
verified five checks with zero errors. It inferred progress in
`ScanChunk` and `CountDown` without hints. The stream loop, `Search`
and `Run` each explicitly allow nontermination.

- Removing the permission from `Run` alone failed at its call to
  `Search`.
- Removing all three permissions failed at the stream loop. Changing
  `Read` to return zero immediately still failed with the same
  contract. With the stronger promise `ensures n == 0`, the same
  loop passed and all five checks succeeded.
- Stalling the chunk counter or recursing on unchanged input failed
  the corresponding termination check.

Dafny also reported errors parsing counterexample models on the
failed proof runs. The findings use the reported check locations.
The immediate EOF version illustrates why a failed check alone
cannot establish that a program runs forever.

Run with Dafny on the path. The original and `known` should pass.
The five remaining variants should fail.

```sh
src=docs/research/termination.dfy
out=$(mktemp -d)
sed '/method Run()/,$ { /decreases \*/d; }' "$src" > "$out/caller.dfy"
sed '/decreases \*/d' "$src" > "$out/stream.dfy"
sed 's/n := 1;/n := 0;/' "$out/stream.dfy" > "$out/eof.dfy"
sed 's/ensures n <= 8192/ensures n == 0/' "$out/eof.dfy" > "$out/known.dfy"
sed 's/end := end + 1/end := end + 0/' "$src" > "$out/stall.dfy"
sed 's/CountDown(n - 1)/CountDown(n)/' "$src" > "$out/recursion.dfy"
dafny verify "$src"
dafny verify "$out/known.dfy"
for name in caller stream eof stall recursion; do
    dafny verify "$out/$name.dfy"
done
```
