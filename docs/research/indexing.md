# Can the compiler prove grep's byte reads are safe?

Yes for the [audited matcher](complexity/grep-before-semicolons.txt). A small
[checker](indexing.py) proved all six arithmetic and indexing
requirements without changing the source. It also accepted a version
that misses the last match. Safe reads and correct answers need
different tests.

## How research languages handle the same problem

### Where does the bound come from?

[ATS](https://ats-lang.sourceforge.net/LIBRARY/prelude/SATS/DOCUGEN/HTML/arrayref.html)
offers two array representations. With `arrayref(T, N)`, the index
must be statically valid. With `arrszref(T)`, the array carries its
size and a bad index raises an exception. Both use `a[i]`. A reader
has to look up the array type to know whether a read can fail.

[Idris 2](https://github.com/idris-lang/Idris2/blob/main/libs/base/Data/Vect.idr)
takes an index of type `Fin n` to read a vector of length `n`.
Think of it as an integer already known to be less than `n`. Its
[integerToFin](https://github.com/idris-lang/Idris2/blob/main/libs/base/Data/Fin.idr)
function converts an arbitrary integer to `Maybe (Fin n)`. A success
can justify several reads. A second vector of the same length can
use the same index. The length determines where the index is valid.

For Alunan, an ordinary `if i < bytes.len()` can give the same local
evidence. The index can come from the command line. The compiler only
needs to show that every path reaching the read has a suitable bound.

[Futhark](https://futhark-lang.org/blog/2026-11-14-fixing-failure-handling.html)
shows the cost of a different choice. It supports dynamic bounds checks
in GPU code. When one thread fails, other threads may still need to
reach a shared synchronization point. That failure becomes observable
outside the program. In grep the analogous design question is which
exit a failed read takes while the function owns a buffer. Alunan's
[error boundaries](../adr/0016-typed-blocks.md) already answer that
question for an explicit `?`.

### What does addition mean?

[F*'s machine integer tutorial](https://fstar-lang.org/tutorial/book/part3/part3_interfaces.html)
defines an addition that requires the result to fit and a separate
`add_mod` that wraps. Its [array library](https://fstar-lang.org/tutorial/book/pulse/pulse_arrays.html)
requires evidence that an index fits the current array. Proving a sum
fits its integer type still leaves the array bound to check.

[Wuffs](https://github.com/google/wuffs/blob/main/doc/glossary.md)
distinguishes ordinary, modular and saturating arithmetic. On eight
bits, adding 70 to 200 gives 14 with wrapping and 255 with saturation.
The ordinary sum 270 cannot fit. Wuffs also uses
[facts from branches](https://github.com/google/wuffs/blob/main/doc/note/facts.md)
and supports explicit loop invariants. Alunan needs the compiler to
find the relevant loop facts itself.

### Who supplies the loop facts?

[Flux](https://arxiv.org/abs/2207.04034) is a research verifier for Rust.
It infers loop annotations. Its [overflow policy](https://flux-rs.github.io/flux/guide/specifications.html)
is configurable. The earlier [Flux experiment](automatic-refinements.md)
used strict overflow and panic checks. It verified a Rust equivalent
of the matcher, but lost the relationship between two counters in
another loop. That matters for diagnostics. A failed proof can mean
that the checker forgot a fact.

## Checking the actual Alunan source

```sh
uv run --script docs/research/indexing.py
```

The script parses the pilot with the [existing grammar](complexity/pilot.lark)
and visits only `matches`. It translates the loop entry, back edge and
exit into reachability rules for [Z3's Spacer engine](https://microsoft.github.io/z3guide/docs/fixedpoints/engineforpdr/).
The question at each operation is whether execution can reach it with
an invalid operand or result. The solver infers facts across iterations.
The script supplies no relationship between the loop counters and lengths
beyond what it reads from the program.

Let `n` be the line length and `m` the pattern length. Both are between
zero and a fixed but symbolic maximum `MAX >= 2`. This includes the
usual 32-bit and 64-bit unsigned ranges. The checker uses mathematical
integers and asks whether each intermediate result fits before it
could wrap. It treats each byte comparison as capable of either outcome.

| Operation | Why it is safe |
| --- | --- |
| `n - m` | The first return excludes `m > n`. |
| `start + i` | `start <= n - m` and `i < m` imply `start + i < n <= MAX`. |
| `line[start + i]` | The sum is nonnegative and strictly below `n`. |
| `pattern[i]` | Short-circuit evaluation checks `i < m` before either read. |
| `i += 1` | The loop body runs only when `i < m`, so the new value is at most `m`. |
| `start += 1` | An empty pattern returns true at the first offset. Reaching the increment implies `m >= 1`, so `start < n`. |

The last argument needs the return inside the loop. The
[`SearchPattern` requirement](../adr/0034-general-refinements.md)
applies to `search`. The matcher itself accepts any byte pattern.

## What broke when I edited the loop?

Each row changes one thing in memory. The script checks the first
operation it cannot establish in source evaluation order.

| Edit | Result and an example |
| --- | --- |
| Remove the length guard | `n - m` underflows for an empty line and a one-byte pattern. |
| Write `start + m <= n` instead | The addition can overflow before the comparison. With an eight-bit limit of 255, `n = 255`, `m = 3` and no match, the final test tries to compute `253 + 3`. |
| Allow `i <= m` | Both lengths can be zero. The first read asks for byte zero of an empty line. |
| Compare the bytes before testing `i < m` | The empty case fails again. A later guard cannot protect an earlier load. |
| Remove the successful return | With `m = 0` and `n = MAX`, the outer loop can increment `MAX`. |
| Advance `start` by two | At `start = 254`, `n = 255`, `m = 1`, the next start would be 256. |
| Change the outer `<=` to `<` | All six safety checks pass. The matcher misses `ark` at the last offset in `bark`. |

The eight-bit examples illustrate the arithmetic with small numbers.
The model permits the full unsigned length range. A target that caps
slice lengths below that maximum can establish additional facts.

The first version used concrete maxima. Some queries hit the five-second
limit even at eight bits. Keeping the maximum symbolic let all eight
cases finish within the limit per query. This result is sensitive to
how we present the problem to the solver. It makes no prediction about
compile time for a whole program.

The checker covers a small subset of the pilot grammar. It assumes
valid immutable byte slices and models neither their storage nor the
C backend. The [termination experiment](termination.md) adds two
progress checks. Neither mode proves substring correctness. A
possible failure in this model needs a concrete witness before we
describe it to a programmer as a demonstrated bug.
