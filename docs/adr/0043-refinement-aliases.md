# 0043. Give refinement aliases value parameters

Status: Accepted

## Context

Can grep accept a full read of 8,192 bytes? Can it use the returned
count as an index? Start in the [pilot](../../examples/grep.alu).

```sh
rg -n 'fn read|into.len|Input.read|end < n|chunk\[end\]' examples/grep.alu
```

The result permits equality. The loop requires a strict upper bound.
Both rules matter on the last byte. An agent reviewing the proposed
version below can search for `AtMost` and `IndexBelow` across APIs.
It takes one more lookup at each definition to confirm the inequality.
The reader still has to follow the loop guard to see why the read fits.

## Decision

Allow a library to name a [refinement](0034-general-refinements.md)
that refers to a value supplied at the use site. Keep inline refinements
available. Use parentheses for value arguments in type positions and
keep angle brackets for types such as `Result<T, E>`.

```text
type AtMost(limit: usize) = { n: usize | n <= limit }
type IndexBelow(limit: usize) = { i: usize | i < limit }

effect Input {
    fn read(into: &mut [u8])
        -> Result<AtMost(into.len()), ReadError>
}

fn byteAt(bytes: Bytes, i: IndexBelow(bytes.len())) -> u8 {
    bytes[i]
}
```

The handler must prove the count fits the destination. After `?`, the
caller knows `n <= chunk.len()`. A full read allows `n == chunk.len()`,
so `byteAt(&chunk, n)` would fail to compile. Inside `while end < n`,
the checker can prove `end < chunk.len()` and accept `byteAt(&chunk, end)`.
The call needs no conversion or second check.

### A bound can leave out a promise

The [checked index helper](0042-reusable-indices.md) promises to return
the requested index on success. A result of `IndexBelow(limit)` alone
would let the helper substitute zero for any valid index. Use both
arguments to retain the promise.

```text
type CheckedIndex(raw: usize, limit: usize) = { i: usize | i == raw && i < limit }

fn checkIndex(raw: usize, limit: usize)
    -> Result<CheckedIndex(raw, limit), BoundsError> {
    if raw < limit {
        return Ok(raw)
    }
    Err(BoundsError.OutOfRange)
}
```

A caller can pass the result to `byteAt` whenever the bound suffices.
The checker can forget the equality when the callee only needs the
inequality. Keep a one-off relationship inline when a name would hide
what the function promises.

## Rules for the first implementation

1. Start with `usize` parameters and a refinement of `usize`. Accept
   unsigned literals, values in scope and lengths of borrowed slices.
   A parameter can refer to an earlier argument. A result can refer
   to any input. The length of `into: &mut [u8]` stays fixed while
   the handler writes its bytes. Leave resizable owners for later.
   [ADR 0044](0044-pure-functions.md) explores calls in alias arguments.
2. Resolve names before substituting arguments. Each use refers to
   the value at that point. With `let saved: AtMost(n) = count`,
   reassigning `n` leaves the old relationship intact. Using `saved`
   against the new limit needs evidence about that limit.
3. Expand an alias to the same condition as its inline spelling.
   Give it no separate identity. Use the existing proof budget and
   [overflow rules](0041-indexing-and-arithmetic.md). No type annotation
   can read input, validate a value at runtime or call a handler.
4. Erase the alias after checking. Keep the underlying `usize` and any
   explicit guard. Generate one implementation for different runtime
   lengths. The bound adds no field, hidden argument or branch.
5. Keep the alias and its definition location for diagnostics. Report
   the expanded condition at the failing use. Track the expanded
   contract as an [incremental dependency](0037-incremental-compilation.md).

## Checks for the prototype

- Run the [syntax experiment](../research/refinement-aliases.md).
  Include the case where a caller writes `AtMost(n)` and the alias
  also calls its result `n`.
- At length zero accept a count of zero and reject every byte index.
  At length 8,192 accept a count of 8,192 and a final index of 8,191.
  Reject indexing with the count alone. Show both
  `IndexBelow(chunk.len())` and the missing `n < chunk.len()`.
- Save 5 under a limit of 8. Change the limit to 3. Reject passing
  the saved value where `AtMost(3)` is required. Reject an effectful
  call in a type even if a handler is in scope.
- Change only `AtMost` to use `<`. A handler returning the full
  length must fail in both a cached build and a clean one. Compare
  generated C for the original aliases and the inline forms.

## Compiler checks

Run `cargo test --locked refinement_aliases`. The [count program](../../tests/programs/count-bounds.alu)
uses one value parameter per alias. Its handler returns the entire
destination length. Changing only the comparison in `AtMost` makes
the handler fail in both cached and clean checks. The native test
compares the generated C byte for byte with the inline version.

The solver represents an error by a negative number. This lets
`firstIndex(0)` return `Err(BoundsError)` even though no index fits.
Only a successful scalar extraction establishes the strict bound.
The interpreter and native code keep the usual tagged result.

The [column comparison](../../tests/programs/reusable-indices.alu)
also checks a two-argument alias. The checker resolves each name to
its parameter position before it substitutes the caller's arguments.
Run `cargo test --locked reusable_indices` to check the equality and
upper bound independently.

## Refinements with a policy argument

In [the topic program](../../tests/programs/policy-refinement.alu),
search for `Topic<T>`. The alias applies `topicMatches` to the same
policy and byte view. The compiler checks the generic function with
an unknown prefix. A literal inside that function needs a guard if
its validity depends on the prefix. At a call with a concrete type,
the compiler can evaluate the predicate on the literal.

A guard for [a different policy](../../tests/programs/policy-refinement-wrong.alu)
cannot justify a call, even if the policies currently agree. When
both guards appear in source, the compiler can reuse one evaluation
for identical rules. Changing one prefix separates the evaluations.

Run `cargo test --locked policy_refinement`. The tests cover parameters,
local annotations and returned views. A program that uses a matcher
only in a type gets the same literal checks and emits no matcher code.
