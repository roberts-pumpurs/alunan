# Can grep finish every read and still run forever?

Yes. The [pilot](../../examples/grep.alu) has a bound for one read.
It has no bound on the number of reads. The [termination rule](../adr/0045-termination.md)
makes that distinction visible to callers through `Stall`.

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

## Mutual tail calls

Run `python3 docs/research/pilot/tail_calls.py` on arm64 macOS. The
[probe](pilot/tail_calls.py) alternates two unsigned recurrences for
one million steps. A Python loop checks each result modulo 2 to the
power of 64. Each process runs with a 1 MiB stack. The two functions
take and return the same types. The third implementation puts both
updates inside one loop.

| Clang flags | Implementation | Median CPU time, µs | Executable bytes |
| --- | --- | ---: | ---: |
| `-O0` | Ordinary call | Signal 11 | 33,560 |
| `-O0` | Required tail call | 1,787.5 | 33,560 |
| `-O0` | Loop | 1,711 | 33,544 |
| `-O2` | Ordinary call | 893 | 33,560 |
| `-O2` | Required tail call | 894 | 33,560 |
| `-O2` | Loop | 893 | 33,512 |

Successful variants ran 12 times in rotating order. Compile and link
took 41 to 62 milliseconds in one build per variant. Those samples
cannot establish a build speed difference.

Use [Clang's musttail attribute](https://clang.llvm.org/docs/AttributeReference.html#musttail)
when signatures match. It requires a tail transfer even at `-O0`.
The loop also stayed within the stack budget. Combining functions
into one loop would require remapping their locals, branches and
source tables. The separate functions preserve all three.

Run `cargo test --locked mutual_tail` for Alunan. Both the interpreter
and unoptimized native program completed calls with depths 1,000,001
and 1,000,002 on a 1 MiB stack. The interpreter saves all arguments
above the current frame before replacing its slots. Native code
releases any reserved array space before transferring control.

## Decreasing once per cycle

The original compiler required a decrease on every call inside a
recursive group. That rejects a helper which simply forwards its
arguments to another member. The revised compiler permits direct
forwarding if every path back crosses a call with a proven decrease.

[The experiment](pilot/tail_cycles.py) gives each of three functions
two possible destinations. Each of the six directed edges can be
absent, pass `n` or pass `n - 1`. All functions return at zero.
An independent Boolean per function lets a caller select any simple
cycle. The reference enumerates all permutations of two or three
functions and checks the calls along each cycle, including the last
call back to the first function.

| Graphs | Count | Every call decreases | Every cycle decreases |
| --- | ---: | --- | --- |
| No recursion or every recursive call decreases | 178 | Accepted, 9.47 ms | Accepted, 9.43 ms |
| Forwarding with a decrease on every cycle | 318 | Rejected, 15.31 ms | Accepted, 10.13 ms |
| At least one cycle passes the same counter throughout | 233 | Rejected, 18.23 ms | Rejected, 15.66 ms |

Times are median wall times per `check` invocation across each group
on one arm64 Mac. Each graph ran once per compiler with a fresh cache,
including process startup. The old compiler ran first. Use the
acceptance counts to choose the rule. The timings include different
amounts of diagnostic work.

Run the first command with a release binary built at `94b39aa`.
Build the current compiler with `cargo build --locked --release`.

```sh
python3 docs/research/pilot/tail_cycles.py --strict /tmp/alu-strict
python3 docs/research/pilot/tail_cycles.py target/release/alunan
cargo test --locked mutual_tail
```

[The relay](../../tests/programs/mutual-tail-forward.alu) also exposed
a native code generation error. When a return immediately followed
a label, Clang parsed the `musttail` attribute as a declaration
attribute. Surrounding the return with braces keeps the attribute
on the statement. The example then ran with a 1 MiB stack at
`-O0` and passed the native sanitizer tests. The proof adds no
runtime counter or branch.

## Computed arguments

Replace each `n` argument on a forwarding edge with `n - 0`.
The reference still classifies the original graph. This edit tests
whether the compiler depends on the argument occupying the original
parameter slot. Build the first release compiler at `c62de75` and
save it as `/tmp/alu-before-forward`.

```sh
cargo build --locked --release
python3 docs/research/pilot/tail_cycles.py --computed --strict /tmp/alu-before-forward
python3 docs/research/pilot/tail_cycles.py --computed target/release/alunan
python3 docs/research/pilot/tail_cycles.py target/release/alunan
```

All three runs rejected the 233 stalled graphs. Both runs with the
revised compiler accepted all 496 terminating graphs. The old compiler
rejected 318 of those when a call computed an equal value. The table
reports median milliseconds for one invocation per graph on the M4 Pro.
Each invocation used an empty cache. Other compiler jobs ran during
the experiment, so use the counts to compare correctness.

| Group | Previous, computed | Revised, computed | Revised, direct |
| --- | ---: | ---: | ---: |
| Strict or acyclic | 10.02 | 10.77 | 8.50 |
| Decrease elsewhere in the cycle | 19.05 | 19.44 | 10.16 |
| Stalled | 25.11 | 27.19 | 17.20 |

These graphs suggested skipping queries for identical parameter slots.
The [reachability test](#reachability-before-cycle-detection) below
exposed a false rejection in that shortcut.
The [variable step case](../../tests/programs/mutual-tail-computed.alu)
also checks a step of zero through 50,001 iterations. An edit that
increases the second counter when the first stays equal must fail.

## Reachability before cycle detection

An independent review found a case the 729 graphs omit. Every edge
in those graphs is reachable for some input. In
[mutual-tail-unreachable.alu](../../tests/programs/mutual-tail-unreachable.alu),
`n < 0` is false for every `usize`. The call to `pong(n)` cannot run.
The compiler at `36fffea` skipped its reachability check because
the other edge used `n - 0`. After proving that expression equal
to `n`, it counted both calls as a possible cycle. Writing `n` on
both edges or `n - 0` on both edges passed.

Check reachability before counting any mutual tail call. The same
solver query that proves a strict decrease can prove that a call
never runs. The compiler now accepts all four spellings of the
unreachable case and rejects all four after changing the guard
to `n == 0`. Run `cargo test --locked mutual_tail`.

Save the release compiler at `36fffea` as `/tmp/alu-direct-skip`.
The commands below repeat the previous graph experiment.

```sh
cargo build --locked --release
python3 docs/research/pilot/tail_cycles.py /tmp/alu-direct-skip
python3 docs/research/pilot/tail_cycles.py target/release/alunan
python3 docs/research/pilot/tail_cycles.py --computed target/release/alunan
```

All three runs accepted 496 graphs and rejected 233. On the M4 Pro
the median cold check for 318 forwarding graphs took 10.83 ms with
the shortcut, 17.69 ms with every edge checked and 20.20 ms with
every edge checked and computed arguments. These runs include
process startup. Other tests ran concurrently. Checking every edge
also removed 31 lines from the termination module. Keep that simpler
rule. Any future shortcut must pass the mixed spelling examples.

## Repeated counter states

[The reduction](../../tests/programs/loop-progress-sum.alu) exchanges
two units of one counter for one unit of the other. The total falls
on every step. Either counter can increase, so neither order of
lexicographic comparison proves termination.

[The experiment](pilot/loop_measures.py) varies the two decrements
between one and two and the two increments between zero and three.
The reference follows every starting pair in `0..=12` to an exit or
a repeated pair. Both counters stay in that range once inside it.
Above that range, the first arm exits or reduces the left counter.
The second arm reduces the right counter and leaves the left at
most four. If the right counter still exceeds twelve, a subsequent
first arm must exit. This covers all inputs for these 64 functions.

On the arm64 Mac, each debug compiler checked each program once
with a fresh cache. Times include process startup. All three
compilers rejected all six cycles.

| Proof | Finite programs accepted out of 58 | Median cold check |
| --- | ---: | ---: |
| Guard order at `bbe3352` | 16 | 104.02 ms |
| Guard order, then sum | 19 | 122.20 ms |
| Guard order, then repeated states | 58 | 213.52 ms |

The sum variant compares mathematical integers. It requires a strict
decrease on every step that returns to the guard. Allowing a different
proof on each step would accept [this cycle](../../tests/programs/loop-progress-sum-cycle.alu).
At `(2, 0)` the left counter falls and the total rises. At `(1, 2)`
the total falls and the left counter rises. The two steps return to
`(2, 0)`.

Positive weights can prove 35 of the 64 programs. For decrements
`x` and `z` and increments `y` and `w`, the ratio of left to right
weights must exceed `y / x` and, for positive `w`, stay below
`z / w`. The remaining finite programs rely on the exit at ten.
Checking which states can follow each other captures that exit.
Keep the guard order as the first proof. Query repetition only if
the target admits a step that fails that proof.

To reproduce, build the previous compiler and the
[sum variant](pilot/loop-sum.patch) in a temporary directory.
Run the three compilers on the same sources in order.

```sh
root=$PWD
work=$(mktemp -d)
git archive bbe3352 | tar -x -C "$work"
(
  cd "$work"
  cargo build --locked
  cp target/debug/alunan "$work/tuple"
  git apply "$root/docs/research/pilot/loop-sum.patch"
  cargo build --locked
  cp target/debug/alunan "$work/sum"
)
cargo build --locked
python3 docs/research/pilot/loop_measures.py "$work/tuple" "$work/sum" target/debug/alunan
```

## Grouping loop checks

The reduction at `53cdf33` took nine solver queries. Four checked
individual arithmetic sites with symbolic bounds. One of those
needed another query with target bounds. The checker now proves
these sites together, then checks the guard counters at the target
width. This takes four queries in total.

Each row compares debug compilers on the 64 loops above, once per
program with a fresh cache. All runs agreed on the verdicts.

| Retry after the first combined query | Median at `53cdf33` | Median with retry |
| --- | ---: | ---: |
| Repetition and arithmetic in one query | 204.78 ms | 203.77 ms |
| Separate arithmetic at the target width | 206.34 ms | 167.21 ms |
| Separate arithmetic with symbolic bounds that fit the literals | 210.01 ms | 195.45 ms |

The target width retry exhausted the five-second function budget
on the matcher with `i += 0`. It reported an inconclusive subtraction
at the outer loop. The symbolic retry proved the arithmetic in
60 ms and reported the stalled inner loop. Keep the symbolic retry.
Comparing the 500 examples and test programs with `53cdf33` preserved
all statuses and diagnostic bytes.

Save a debug build of `53cdf33` as `$previous`. Run these commands
from the repository root with the current debug build.

```sh
python3 docs/research/pilot/loop_measures.py "$previous" target/debug/alunan
python3 docs/research/pilot/target_proofs.py --corpus "$previous" target/debug/alunan
cargo test --locked a_loop_cannot_count_a_fresh_local_as_progress
target/debug/alunan check tests/programs/loop-progress-sum.alu --trace
```

The trace shows solver queries on a cold check. A warm check can
reuse the proof.

## Reusing local decrease proofs

Build each compiler with `cargo build --release --locked`. Run the
following commands from the checkout containing the updated script.
Pass the release binary from `031ab6c` for the strict-only cache.

```sh
python3 docs/research/pilot/tail_cycles.py target/release/alunan --reuse
python3 docs/research/pilot/tail_cycles.py target/release/alunan --reuse --computed
```

For each of 729 graphs, check the same file once with an empty home
and once with the home shared by all edits. Compare status and both
output streams byte for byte. Repeat with `n - 0` in place of `n`.
Both compilers agreed with the reference and their own fresh checks
on all 1,458 inputs. Each row gives median wall time in milliseconds
on one arm64 Mac with the test suite idle.

| Equal argument | Cache | Fresh | After edit |
| --- | --- | ---: | ---: |
| `n` | Strict decreases only | 14.91 | 12.91 |
| `n` | Classify every call | 15.20 | 4.38 |
| `n - 0` | Strict decreases only | 19.03 | 16.13 |
| `n - 0` | Classify every call | 18.16 | 4.39 |

Keep the classification. It saves repeated solver queries when the
call destination changes but the counter arguments stay the same.
These graphs reuse a small set of function bodies. The timings say
little about edits that change the arithmetic in every function.
