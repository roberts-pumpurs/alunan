# Can an alias refer to a runtime length?

The [audited grep pilot](complexity/grep-before-semicolons.txt) already has a type that depends
on a value. A successful read returns `{ n: usize | n <= into.len() }`.
The compiler can check the relationship for any slice length. The
[decision](../adr/0043-refinement-aliases.md) gives that condition a name,
`AtMost(into.len())`.

## How much dependent typing does this need?

[Rust const parameters](https://doc.rust-lang.org/reference/items/generics.html#const-generics)
can describe the length of an array such as `[u8; N]`. In grep, even
with an array of known size, the number of bytes returned by stdin
varies on every read. A helper can require an index below that count
without knowing the count when compiling the helper.

[LiquidHaskell](https://ucsd-progsys.github.io/liquidhaskell/specifications/#type-aliases)
accepts both type and value parameters on refinement aliases. Its
[range example](https://ranjitjhala.github.io/static/vazou.pdf#page=25)
uses two function arguments as bounds on each element of the result.
Its [vector example](https://ucsd-progsys.github.io/liquidhaskell/blogposts/2013-03-04-bounding-vectors.lhs/)
uses equal lengths to access two arrays with a single loop index.
For Alunan, spelling out each parameter's type lets a reader identify
a value parameter without learning a capitalization convention.

[Flux](https://flux-rs.github.io/flux/guide/specifications.html#type-aliases)
pairs a Rust alias with a refinement declaration. Its lower-bound
example separates the limit supplied at the use site from the value
being constrained. Alunan can express both in one definition.
In `type AtMost(limit: usize) = { n: usize | n <= limit }`, the caller
supplies `limit` and the checker tests each candidate `n` against it.

[Dependent ML](https://www.cs.cmu.edu/~fp/papers/popl99.pdf) restricts
what can appear in types. Xi and Pfenning connect pure constraints
to runtime values and explain why their system needs annotations.
An explicit bound in a function signature gives Alunan a similar
division of work. The author states the promise. The compiler checks
the implementation and each caller against it.

[F*](https://fstar-lang.org/tutorial/book/part2/part2_equality.html)
can evaluate a factorial while comparing two types. It can even use
a Boolean to select between integer and Boolean types. Neither ability
is needed here. Every instance of `AtMost` has the same representation
and a condition the existing refinement rules can express.

[Idris 2](https://idris2.readthedocs.io/en/stable/tutorial/multiplicities.html#erasure)
lets authors mark an argument for erasure. Its vector example shows
why this matters. Code that returns the length directly must have
access to that length at runtime. In Alunan, `checkIndex(raw, limit)`
still needs the ordinary `limit` argument for its comparison. Referring
to that limit in the result type requires no extra runtime argument.

## Experiment on the Alunan signatures

```sh
uv run --script docs/research/refinement_aliases.py
```

The [script](refinement_aliases.py) extends two rules of the
[pilot grammar](complexity/pilot.lark) in memory. Lark built the
strict LALR parser without conflicts. The script rewrites the pilot
and the [index helpers](../adr/0042-reusable-indices.md) in memory,
parses both versions and compares their syntax trees after expanding
the aliases and giving each constrained value a common internal name.

| Use | Condition after expansion |
| --- | --- |
| `AtMost(into.len())` | `value <= into.len()` |
| `IndexBelow(bytes.len())` | `value < bytes.len()` |
| `CheckedIndex(raw, limit)` | `value == raw && value < limit` |

All three contracts matched their inline forms. Changing `<=` to `<`
changed the first contract. Removing `value == raw` changed the third.

One more test matters for safety. Suppose the caller's limit is named
`n`. Substituting its spelling into `AtMost(n)` gives the wrong answer.

```text
{ n: usize | n <= n }    // Every usize passes, including 4 at limit 3.
{ j: usize | j <= n }    // The right side refers to the caller's n.
```

The script keeps the caller's argument separate when it renames the
bound variable. The second form matches. A compiler should resolve
each name to its declaration before expansion.

The experiment covers these comparisons on `usize` only. It accepts a
wider expression grammar than ADR 0043 permits. It does not check effects,
mutable borrows, solver performance or generated code. Equal expanded
conditions let the compiler ask the same proof questions. Parsing,
name resolution, diagnostics and cache invalidation still cost work.
