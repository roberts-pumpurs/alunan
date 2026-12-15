# Which inferred facts should cross a function call?

Can a caller read `left[0]` after checking `mid > 0`? Search for
`fn splitAt`, `left.len()` and `left[0]` in [ADR 0056](../adr/0056-slice-results.md).
Assume the caller already knows `mid <= buffer.len()`.

```text
let (left, right) = splitAt(&mut buffer, mid)
if mid > 0 {
    inspect(left[0])
}
```

Inside `splitAt`, the checker can infer that `buffer[0..mid]` has
length `mid`. The plain return type `(&mut [u8], &mut [u8])` promises
separate views. It permits an empty first result for any valid input.
The [current call rule](../adr/0036-compiler-architecture.md) therefore
rejects this read, even for a private helper.

If the caller wants the first byte whenever one exists, it can write
`if left.len() > 0` instead. If the caller needs every positive
`mid` to produce a byte, changing the guard could silently skip work.
That expectation belongs in a checked contract.

## Try changing only the body

```sh
uv run --script docs/research/refinement_inference.py
```

The [model](refinement_inference.py) represents six implementations by
the endpoints of two slices in one buffer. It checks bounds and
separation first. It then asks Z3 which of three candidate facts hold
for every valid input. Here `n` is the input length.

- `left.len() == mid`
- `mid == 0 || left.len() > 0`
- `right.len() == n - mid`

The model hides the body and gives only the proved facts to three
callers. Each column shows whether the corresponding read is safe
under its guard. This tests a proposed private inference policy.

| Body | `left[0]` if `mid > 0` | `left[i]` if `i < mid` | `right[i]` if `i < n - mid` |
| --- | --- | --- | --- |
| Split at `mid` | Yes | Yes | Yes |
| Compute the cut as `n - (n - mid)` | Yes | Yes | Yes |
| Return the last `mid` bytes first | Yes | Yes | Yes |
| Limit the first view to one byte, keep the suffix | Yes | No | Yes |
| Return an empty first view, keep the suffix | No | No | Yes |
| Return the prefix and the whole input | Reject body | Reject body | Reject body |

The third row still needs a [test for order](split-contracts.md).
The fourth shows why a weaker guarantee can be useful. With the
conditional candidate removed, the model also loses the first read
in that row. The code is unchanged. The set of facts the compiler
knows how to express changed.

A plain signature alone justifies none of these guarded reads.
Declaring only the first length justifies the first two. If the body
later caps the first view at one byte, that declaration fails at the
helper. With private inference, the error appears at the unchanged
second caller instead.

This is a symbolic experiment over unsigned 64-bit inputs. The
candidates are hand-selected. The model neither discovers candidate
formulas from Alunan source nor checks lifetimes. It measures no
compiler timings.

## Approaches from other languages

- [Liquid Types](https://ranjitjhala.github.io/static/liquid_types.pdf#page=1)
  builds refinements from a finite vocabulary of logical predicates.
  The vocabulary limits which safe uses the checker can establish.
  Our three candidates demonstrate that tradeoff.
- [Local Refinement Typing](https://ranjitjhala.github.io/static/local_refinement_typing.pdf#page=2)
  describes Fusion. Exported functions and cycles provide boundaries
  for inference. The solver can derive precise intermediate facts
  within its supported logic. A private helper that calls itself
  needs a different treatment from a straight-line slice operation.
- [Futhark's size rules](https://futhark.readthedocs.io/en/latest/language-reference.html#complex-slicing)
  give many complex slices an unknown size. A value can still have
  a usable type even when a particular length relationship is lost.
- [Neurosymbolic Modular Refinement Type Inference](https://ranjitjhala.github.io/static/icse25-neurosymbolic-refinement-inference.pdf#page=3)
  uses a language model to propose annotations and LiquidHaskell to
  check them. Alunan could offer an agent a verified source edit.
  The compiler would still have to reject every unproved promise.

### A refactor that changes an inferred interface

[TypeScript 5.5](https://www.typescriptlang.org/docs/handbook/release-notes/typescript-5-5.html#inferred-type-predicates)
requires a single return for this form of predicate inference.
I tested two versions of the same exported function in `helper.ts`.

```ts
export function isDefined(x: number | undefined) {
    return x !== undefined
}
```

Replace its body with these two lines.

```ts
if (x === undefined) return false
return true
```

Keep `use.ts` unchanged.

```ts
import { isDefined } from './helper'
export function print(x: number | undefined) {
    if (isDefined(x)) return x.toFixed()
}
```

```sh
npm exec --yes --package typescript@5.5.4 -- tsc --strict --declaration --emitDeclarationOnly use.ts
```

The first version emitted `x is number` in the declaration and the
caller passed. The second emitted `boolean` and the caller failed
with TS18048. Both helpers compute the same Boolean. Only the first gives the
caller the information it needs for the method call.

## What to try in Alunan

Keep automatic inference inside every function. When a caller lacks
a fact, try to prove a small result contract before suggesting it.
For the first read above, show both ways to establish the bound.

```text
error: left[0] may be out of bounds
    splitAt returns a slice with no declared minimum length
    mid > 0 does not establish left.len() > 0
help: check left.len() > 0 here
help: splitAt also satisfies { left: &mut [u8] | left.len() == mid }
```

I would keep private callers on declared contracts for the first
compiler. As an experiment, let nonrecursive private helpers expose
proved result lengths within one file. Keep input requirements,
effects, lifetimes and public guarantees explicit. Never infer a
stricter input requirement to make an invalid implementation pass.

Under [incremental compilation](../adr/0037-incremental-compilation.md),
a caller using an inferred fact would depend on the helper's proved
result facts. Recheck the edited body. Reuse caller checks when those
facts stay equal. If a fact disappears, point to both the changed
return and the dependent read. A reviewer would have to follow the
private body to discover the dependency. Keep this policy experimental
until it saves enough repeated declarations to justify that cost.
