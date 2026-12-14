# How far can Alunan check refinements without handwritten proofs?

Can an agent tell whether grep can index past the end of a read?
Search for `Input.read` in the [pilot](../../examples/grep.alu). Follow
`n` to `while end < n` and `chunk[end]`. The missing fact is that a
successful read fits the supplied buffer. Put it in the effect signature.

```text
effect Input {
    fn read(into: &mut [u8])
        -> Result<{ n: usize | n <= into.len() }, ReadError>
}
```

I recommend checking ranges, lengths, simple arithmetic and reuse of
explicit validations automatically. Let the author state the contract
in a type. Keep loop invariants and solver hints out of Alunan source.
The two experiments below show how far that gets us and where a
correct program can still fail to compile.

## Rust experiment with Flux

[Flux](https://flux-rs.github.io/flux/guide/install.html) checks Rust
functions against refinement types. In [automatic.rs](automatic.rs),
`at` requires an index below the slice length. `guarded` calls it
inside an ordinary `if`. The two nested loops in `matches` have no
annotations at all.

I enabled [strict overflow and panic checks](https://flux-rs.github.io/flux/reference/manifest.html).
Flux checked all seven functions. The test file contains no trusted
function, proof hint or invariant. It imports the library's
[contract for slice length](https://github.com/flux-rs/flux/blob/a7994160c2d4a5bddcce2581b642ca3b779068fa/lib/flux-core/src/slice/mod.rs#L14-L18).
That contract connects a call to `len()` with the length used to
check indexing.

| Independent edit | What Flux reported |
| --- | --- |
| Allow `i == bytes.len()` before calling `at` | Failed precondition at the call. The diagnostic also points at `i < n` in the signature. |
| Remove `n <= size` from `has_newline` | Possible out-of-bounds read at `chunk[end]`. |
| Remove `extern crate flux_core` in the standalone file | Lost the length contract. Even a guarded access could fail verification. |
| Allow `i == pattern.len()` in the inner grep loop | Both byte reads flagged. |
| Skip the last possible start in the outer loop | Accepted. The function only promises a Boolean and safe operations. |
| Add two positive `i32` values and promise a positive result | Possible overflow at the addition. |

The read example models the consumer. Each Alunan handler would have
to establish the count bound. A foreign implementation needs an audited
contract or a check at its boundary. Flux's success here says nothing
about whether a native compiler removes Rust's runtime bounds checks.

### Why two counters are harder to check

`nibbles` writes two four-bit values per input byte. It first checks
`input.len() <= out.len() / 2`. I tried two ways to index the output.

```rust
let mut i = 0;
let mut j = 0;
while i < input.len() {
    out[j] = input[i] / 16;
    out[j + 1] = input[i] % 16;
    i += 1;
    j += 2;
}
```

Flux flagged both writes. The counters start at zero and advance
together, so `j == 2 * i` at each loop entry. Computing `let j = 2 * i`
inside the loop let Flux verify the same writes. This change adds no
branch. A diagnostic that only says "possible out-of-bounds access"
leaves the programmer to discover that relationship.

For Alunan, try deriving this relation from the two increments.
If that fails, show the missing bound, the known facts and where the
checker lost track of `j`. Reserve a definite error example for a
concrete path we can reproduce. An unproved bound alone does not
establish a bug.

## What does a recheck cost?

I measured elapsed time for fresh command processes on an Apple M4 Pro.
Each cell gives the median of nine runs in milliseconds after one
warmup. The sixteen-function input adds fifteen copies of the matcher
with different minimum pattern lengths. The edit changes the first
inner guard from `i < pattern.len()` to `i != pattern.len()`.

| Functions | rustc metadata | Flux empty cache | Flux unchanged | Flux one edit |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 31.5 | 88.6 | 56.2 | 88.1 |
| 16 | 34.1 | 592.1 | 69.9 | 102.1 |

Each trial starts with an empty Flux cache, then reuses that cache
for the unchanged and edited files. The rustc run checks the same
Rust bodies without the Flux import and emits metadata. These timings
include startup. They measure neither linking nor a complete Alunan
build. The repeated functions exercise independent checks. They say
little about changing a shared signature with many callers.

For the Rust prototype, start with local range and branch checks.
Measure which functions need a solver. Cache successful checks using
the body, the contracts it depends on, target arithmetic, checker
version and options. Change a shared contract and compare the cached
result with a clean check before trusting reuse.

## A validator can define the type

The [earlier experiment](general-refinements.md) asked Dafny to prove
that a particular loop implements an independent definition of substring
search. I kept that definition and the return contract, removed the loop
invariants, assertions and termination hints, and checked just the
matcher again. Dafny 4.11.0 could no longer justify the final `false`.
This is a failure to prove a correct implementation.

[guard.dfy](guard.dfy) asks a different question. Has this exact
validator accepted these bytes? The same executable function defines
the [subset type](https://dafny.org/dafny/DafnyRef/DafnyRef.html#sec-subset-types)
and checks the input. Its body is opaque to the caller. The caller
writes an ordinary branch. No proof instructions are needed.

| Edit | Dafny result |
| --- | --- |
| Pass the bytes after a successful check | Accepted. The generated C# calls the validator once on this path. |
| Remove the guard | Rejected at `Valid(raw)`. |
| Append byte 10 after checking and pass the new sequence | Rejected at the changed argument. |
| Change the validator to exclude byte 13 instead of 10 | Accepted. The edit changed the meaning of the type itself. |

That last result matters for review. Search for the predicate definition
to learn what the type guarantees. Test the policy independently with
examples such as a trailing line feed. Keep the same borrowed bytes
immutable while reusing the result. A filesystem permission check
depends on external state and cannot justify a permanent fact.

## What other implementations teach us

- [Liquid Types, table 1](https://ranjitjhala.github.io/static/liquid_types.pdf)
  infers loop facts by testing combinations of candidate conditions.
  Most array benchmarks needed no extra conditions. The authors
  excluded one optimized quicksort and tried simpler variants.
- [Flux, table 1 and section 5](https://arxiv.org/pdf/2207.04034)
  reports two specification lines for 48 lines of Rust in the KMP
  search benchmark. The goal was safe indexing. Proving that every
  reported match is correct would require a stronger specification.
- [LiquidHaskell, table 1](https://ranjitjhala.github.io/static/real_world_liquid.pdf)
  reports 47 supplied candidate conditions for ByteString and 49 for
  Text. A checker that depends on authors supplying those hints would
  miss Alunan's usability goal.
- [Wuffs](https://github.com/google/wuffs/blob/main/doc/note/facts.md)
  tracks facts established by branches and assignments. A write to a
  variable can invalidate facts involving it. This gives Alunan a
  useful rule for a buffer refill.
- [F*](https://fstar-lang.org/tutorial/book/part4/part4_pure.html)
  describes why branches and loops differ. A branch supplies its
  condition. A loop needs a fact that survives every iteration.
  [Dafny's verification guide](https://dafny.org/dafny/VerificationOptimization/VerificationOptimization)
  shows how reasoning about every offset can need explicit help.

## Reproduce

I used Flux [a799416](https://github.com/flux-rs/flux/commit/a7994160c2d4a5bddcce2581b642ca3b779068fa)
with Rust nightly 2026-11-23, Python 3.14 and
[Dafny 4.11.0](https://github.com/dafny-lang/dafny/releases/tag/v4.11.0).
Run from the repository root with Flux, its matching rustc and Dafny
on PATH. [The driver](automatic.py) checks each expected outcome in
a temporary directory. Omit `--bench` to skip timings.

```sh
python3 docs/research/automatic.py --bench
work=$(mktemp -d)
dafny translate cs -o "$work/guard.cs" docs/research/guard.dfy
rg -n 'ValidPattern|create_Valid|_Is' "$work/guard.cs"
sed '/^\/\/ The guard/,$d; /assert /d; /invariant /d; /decreases /d' \
    docs/research/grep.dfy > "$work/stripped.dfy"
dafny verify "$work/stripped.dfy"
```

The last command should fail verification. In the generated C#,
follow `Check` into `create_Valid`. The generated `_Is` helper has a
separate predicate call that this path never invokes.
