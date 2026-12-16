# Alunan language complexity audit

**Start with two functions. Keep the full grep draft as the integration
test.** The first Rust checker should accept `matches` and `report`,
replace output in a test and reject a write hidden inside the matcher.
That answers the first design question without implementing a scheduler,
a filesystem API or a general proof engine.

This is an implementation recommendation for [ADRs 0000 through 0035](README.md#architecture-decision-records).
It changes no decision. A record can describe a library function, a compiler guarantee
or a way of working. Counting records as features would overstate what
a new programmer has to learn.

## What a reader actually has to follow

This audit uses the [120-line draft](research/complexity/grep-before-semicolons.txt)
that preceded [ADR 0062](adr/0062-parser-architecture.md). These are manual
source traces a new contributor or agent can repeat. The line numbers
refer to the audited version.

| Question | Start with this search | What the reader still has to follow |
| --- | --- | --- |
| Can comparing two byte slices print anything? | `fn matches` | No `needs` clause. The checker must enforce the same restriction on its calls. |
| Can an input pattern end in a newline? | `SearchPattern` | Follow `validPattern` back to the guard in `main` and down to `matches`. The refined type is absent at the call. |
| Why is `chunk[end]` safe? | `n <= into.len()` | Connect `Input.read` to `end < n`. The slice at line 66 also needs `start <= end`. |
| Does a failed write leak the pending buffer? | `Buffer.free` | Follow `?` out of `report` and `search`. Check that `defer` belongs to the function and precedes the loop. |
| Can storage be released before that call? | `Free<A>` | Both `appendGrowing` calls can replace storage. The library contract determines when. See [ADR 0028](adr/0028-resource-effects.md). |

The last two questions have different answers. One owner must reach one
final release. Growing its backing storage can release several old blocks.

The [executable audit](research/complexity/audit.py) found three type
declarations, three effect declarations and six function bodies.
The effects column counts entries in `needs`, including
[`Stall`](adr/0045-termination.md) added after the initial audit.
It says nothing about the number of times operations execute.

| Function | Declared effects | Loops | Index or slice sites | `?` sites |
| --- | ---: | ---: | ---: | ---: |
| `main` | 6 | 0 | 1 | 0 |
| `fail` | 1 | 0 | 0 | 0 |
| `validPattern` | 0 | 0 | 0 | 0 |
| `search` | 5 | 2 | 3 | 5 |
| `report` | 1 | 0 | 0 | 1 |
| `matches` | 0 | 2 | 2 | 0 |

**The hardest function is `search`.** At lines 67 to 77, `line` can
borrow either `chunk` or `pending`. The checker has to preserve either
borrow through `report`, allow `pending.clear()` after the last use
and still release `pending` on a write failure. This interaction
deserves an early compiler test even if parsing is unfinished.

## Inventory of words and constructs

The pilot uses **18 distinct syntax words**, including Boolean literals.
This inventory separates spellings seen in the draft and ADRs from a
future list of reserved words. It excludes names in Rust experiments
and words appearing only in foreign language examples.

| Where | Words | What they express |
| --- | --- | --- |
| Pilot declarations | `type`, `effect`, `fn`, `needs` | Aliases, callable operations, function signatures and effect sets |
| Pilot bindings | `let`, `mut`, `move`, `discard` | Bindings, mutation, ownership transfer and explicit unused results |
| Pilot control flow | `if`, `else`, `match`, `return`, `loop`, `while`, `break`, [`defer`](adr/0052-defer.md) | Branches, tail expressions, loops and cleanup on scope exit |
| Pilot literals | `true`, `false` | Boolean values and patterns |
| Other declaration forms | `struct`, `enum`, `trait`, `impl`, `implements`, `self`, `effects` | Named types, methods, conformance, receivers and effect aliases |
| Handling and binding | `handler`, `handle`, `with`, `as` | Handler selection and fresh identities. `allocator` and `grant` name the two provisional binding forms. |
| Ownership beyond grep | `copy`, `only`, `without`, `from` | Aggregate duplication, field selection and borrow dependencies |
| Error handling beyond grep | [`attempt`](adr/0016-typed-blocks.md), [`errdefer`](adr/0051-error-cleanup.md) | Set a local error destination or schedule a release on failure |
| Compile-time evaluation | [`comptime`](adr/0003-compile-time-evaluation.md) | Require a value during compilation |
| Unsettled spellings | `const`, `ensures` | Provisional trait constants and a stronger contract experiment |

Other syntax carries substantial meaning too.

- `<A>` binds or supplies a parameter. A parameter can stand for a
  type, an effect set or an identity. `&`, `&mut` and named lifetimes
  govern borrows. `:` introduces annotations, bounds and typed patterns.
- `|` joins union members and separates a refinement's base from its
  predicate. `->` introduces a result type on functions and typed blocks.
  `?` propagates a failure. `=>` selects a match arm.
- Braces can enclose blocks, refinements, field lists and patterns.
  Parentheses support calls, grouping, tuple and variant patterns.
  `_` discards a binding subject to cleanup rules. `..rest` transfers
  remaining fields. [Callback cleanup](adr/0015-chained-cleanup.md)
  uses ordinary function names.
- The pilot uses `.` calls, `[T]`, array repetition, indexing, half-open
  slices, suffixed integers, byte literals, `//` comments, newlines,
  assignment, `+=`, addition, subtraction, comparisons, negation and
  short-circuit Boolean operations. Other examples add array literals,
  text literals and `||`.

`Result`, `Ok`, `Err`, `Option`, `Buffer`, `finish`, `mapErr` and
`using` are data or library names. `Alloc`, `Free`, `Reset`, `Stall` and
`Suspend` name effects. None needs its own keyword. Keep `scope`,
`distinct`, `async` and `await` out of this grammar. The
[cleanup experiment](research/complexity/defer.py) uses the same
grammar to distinguish `defer` and `errdefer`.

## What the formal checks found

### Two parses for one call

The pilot only uses angle brackets in declarations and type positions.
[Library policies](adr/0035-library-policies.md) also use them in
expressions. Extending the grammar with an explicit generic call
produced **two parse trees** for `send(f<T,U>(x))`.

| Reading | Arguments to `send` |
| --- | --- |
| Generic call | One argument, the result of calling `f` with types `T` and `U` on `x` |
| Comparisons | Two arguments, `f < T` and `U > (x)` |

Changing whitespace should not silently change which function gets
called. Infer call arguments for the pilot. Before adding explicit
generic calls, test a visible marker. The Rust-style control
`send(f::<T,U>(x))` parsed separately from the comparison example.
The audit reserves no new punctuation.

### Two jobs for a vertical bar

Allowing any union as the base in `{ v: A | B | valid(v) }` triggered
a shift/reduce conflict. At the first bar, our one-token parser cannot
decide whether to continue the type or start the predicate. The general
parser found one reading of this example. A conflict in this parser
does not by itself establish ambiguity.

Use existing aliases for now. This form passed the strict parser.

```text
type U = A | B
type T = { v: U | valid(v) }
```

### Where the buffer is freed

A [finite model](research/complexity/cleanup.py) walks the parsed
`search` body after `pending` is bound. It explores both outcomes of
each branch and each `?`. It tracks normal flow, break, return and
propagated error, plus a release count of zero, one or at least two.
Loops revisit a count only when it is new. A `defer` runs on each
exit from the scope that reached its declaration.

| Edit tested in memory | Possible final release counts on modeled exits |
| --- | --- |
| Checked-in pilot | One on success and on a propagated error |
| Put a plain `Buffer.free` just before `Ok(found)` | Zero on a propagated error, one on success |
| Change `defer` to `errdefer` | One on a propagated error, zero on success |
| Move `defer` to the start of the loop body | One per iteration, so a second read can free the owner twice |
| Delete the release | Zero |
| Duplicate the release | Two |

The five `?` sites at lines 56, 70, 74, 84 and 88 exit `search` on
error. The sixth site in `report` returns to its caller. A separate
[experiment](research/complexity/defer.py) replaces the EOF `break`
with an early return. The scheduled release still runs once.

The model counts calls to `Buffer.free` only. It
assumes the pilot's single owner and call shapes, ignores data values
and can explore infeasible paths. It checks neither borrow validity
nor abnormal termination, cancellation or divergence.

## What belongs where

| Keep in the compiler | Keep in a library or the host | Avoid duplicating |
| --- | --- | --- |
| Type identity, alias expansion and refinement checks | Path globs, topic prefixes and their validators | A separate declaration for every policy domain |
| Effect sets, generic substitution and handler checking | Concrete input, output and allocator services | Special syntax per operation |
| Control flow, `?` destinations, union widening and match coverage | `Result`, error payloads, `mapErr` and `finish` | A second propagation mechanism for each error type |
| Moves, borrows, owner consumption and exact identity matching | Buffer growth, storage release and handle close implementations | A cleanup keyword per resource |
| Shared checking of field availability and permissions | Named permission aliases | Separate field checkers for methods and free functions |

A few similarities are misleading. `Free<A>` permits releasing storage.
Ownership requires consuming the owner exactly once. A matching policy
says nothing about possession of a grant. A typed block states a result
type, while `attempt` also redirects errors. Keep those guarantees
independent even if they share an implementation.

Three places to reduce implementation work without changing the source
language stand out.

- Translate `?` to a success branch and an error edge. The current
  function or `attempt` supplies the destination. Run ownership checks
  over both edges, including when a programmer writes `match` by hand.
- Use one field selection operation for `only` and `without`. Compute
  the complement for `without` against the declared fields. Keep
  both spellings because they react differently when a field is added.
- Check the same fresh identity rule for allocators and grants.
  Keep the operations separate. An allocator can release a buffer
  and a directory can open a file.

## Smallest implementation sequence

The table groups the first 36 records by stage. Earlier stages
take only the listed parts of a decision. A later feature can stay accepted while
the compiler rejects its syntax as unsupported.

| Placement | ADRs | What to implement or test |
| --- | --- | --- |
| Constraints throughout | 0000, 0008, 0032, 0035 | Rust compiler, source traces, no hidden validation, ordinary library interfaces |
| One line in memory | 0001, 0007, 0009, 0011, 0012, 0025 | Read-only byte views, safe indexing, direct calls, fixed effects, `Result`, `?`, a replaceable writer |
| Rest of the checked-in pilot | 0004, 0006, 0010, 0013, 0014, 0017, 0020, 0027, 0028, 0034 | Parameterized effects and one allocator identity, `discard`, moves, cleanup, union matching, bounds and validator reuse |
| After the pilot | 0005, 0016, 0018, 0019, 0021, 0022, 0023, 0024, 0026, 0029, 0030, 0031, 0033 | Suspension, local error boundaries, fallible cleanup, field remainders and permissions, stored lifetimes, owned text, filesystem scopes and grants |
| Experiments outside the pilot | 0002, 0003, 0015 | Content addresses, explicit compile-time evaluation and callback-based cleanup |

The current pilot also needs [`Stall`](adr/0045-termination.md) on the
streaming caller and [`defer`](adr/0052-defer.md) for the buffer.
The first stage needs neither.

1. **Check one line.** Construct syntax trees in Rust for `matches` and
   `report`. Include the actual byte loop, length arithmetic, Boolean
   literals, short-circuit evaluation, early returns and a failing
   writer. Reject a hidden write or allocation through a helper.
   Verify that an in-memory handler can replace the writer.
2. **Check the stream.** Parse the draft unchanged. Add arrays, slices,
   mutable borrows, reborrowing of `alloc`, branch joins, tail values,
   exhaustive typed arms, explicit release and the contracts in the
   inventory. Use Rust implementations of the [pilot services](grep.md#provisional-host-and-library-contracts).
   Keep the scan and byte comparisons in Alunan. Reject removal of
   the pattern guard, read-count bound or release. Run the
   [behavior and failure cases](grep.md), including split lines.
3. **Expand only after those checks pass.** Defer callback effect
   inference, source-level handler declarations, trait dispatch,
   standalone typed blocks and general predicate reasoning beyond
   the pilot. Keep required safety checks active. Reject obligations
   the prototype cannot establish. Run the additional experiments
   in the [development plan](README.md#development-plan) independently.

Since the audit, [ADR 0041](adr/0041-indexing-and-arithmetic.md) settled
the indexing and offset rules for `matches`. In the inner loop, `start <= line.len() -
pattern.len()` and `i < pattern.len()` together put `start + i` in
bounds. Check the subtraction and increments too. The
[Flux experiment](research/automatic-refinements.md) establishes a
baseline. If the checker loses one of these facts, report the missing
bound at the access. The [matcher experiment](research/indexing.md)
checks all six operations in the draft.

Before parsing the stream, specify statement boundaries and line
continuation. Mutable reborrowing still needs rules.
[ADR 0053](adr/0053-conditional-borrows.md) covers the branch
that selects `line`. Move `pending.clear()` above
`report(line, pattern)?` at line 74. The checker should reject
that edit because `line` may still borrow `pending`.

## Reproduce and interpret the results

```sh
uv run --script docs/research/complexity/audit.py
```

The [grammar](research/complexity/pilot.lark) treats newlines as
statement separators, allows the pilot's multiline signatures and
reserves explicit generic calls for a separate experiment. It accepts
the checked-in program and rejects three malformed snippets. Pinned
Lark 1.3.1 expands it to 124 productions and 34 nonterminals, including
generated rules. This count reflects how we wrote the grammar. It
cannot tell us how long a Rust programmer needs to learn Alunan.

- [Pinto et al.](https://drops.dagstuhl.de/entities/document/10.4230/OASIcs.SLATE.2022.16)
  describe grammar size and structural metrics. Compare versions only
  with the same counting method.
- [Lark strict mode](https://lark-parser.readthedocs.io/en/latest/how_to_use.html)
  reports parser conflicts. [Earley with explicit ambiguity](https://lark-parser.readthedocs.io/en/latest/parsers.html)
  exposes competing parse trees. Both ran in this audit.
- [PLT Redex](https://docs.racket-lang.org/redex/Testing.html) can
  generate terms and look for counterexamples to semantic properties.
  Once small-step rules exist, try generating programs that combine a
  move, a failed call and a local error boundary. We did not run Redex.

Measure readability separately with the [editing tasks](README.md#3-test-the-editing-workflow).
Record how many definitions a reader visits and which outcomes they
predict incorrectly. This audit includes no timed user or agent study.
