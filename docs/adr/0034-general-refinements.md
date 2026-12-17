# 0034. Prove conditions on ordinary values

Status: Accepted

## Context

Can grep pass an unchecked pattern to `search`? Search the
[pilot](../../examples/grep.alu) for `SearchPattern` to find the
requirement. Search for `search(` to find calls that omit the type
name. In `main`, follow the argument back to the `validPattern` guard.
To review what the guard actually checks, read `validPattern` and
the `matches` loop it calls.

## Decision

A refinement is a type. It describes the values of a base type that
satisfy a condition. Use refinements in named types, parameters and
results, including relationships between values. For example, each
input handler must establish a bound on the number of bytes it returns.

```text
effect Input {
    fn read(into: &mut [u8])
        -> Result<{ n: usize | n <= into.len() }, ReadError>
}
```

On success, the caller can use the bound after `?`. The checker
combines it with `end < n` to justify the read at `chunk[end]`.

Programmers can define predicates with ordinary functions. Require
each predicate to terminate, have no effects and return the same
answer for the same inputs. The compiler checks contracts and infers
facts from control flow automatically. Alunan has no proof scripts,
manual loop invariants or solver hints.

```text
fn validPattern(p: Bytes) -> Bool {
    p.len() > 0 && !matches(p, b"\n")
}

type SearchPattern = { p: Bytes | validPattern(p) }

fn search<A>(pattern: SearchPattern, alloc: &mut Allocator<A>)
    -> Result<Bool, SearchError> needs Input, Output, Alloc<A>, Free<A>, Stall
```

### Two ways to use a checked value

The pilot uses automatic narrowing. Every path reaching the call
has passed the guard.

```text
let pattern = argv[1]
if !validPattern(pattern) {
    return fail(b"grep: expected a nonempty pattern without a newline")
}
let result = search(pattern, alloc)
```

An explicit typed binding after the same guard is equally valid.
Replace the last line with these two lines.

```text
let checked: SearchPattern = pattern
let result = search(checked, alloc)
```

The binding makes the use of `SearchPattern` searchable and places
the compile-time check at the assignment. The direct call keeps a short guard
and its use together. Both forms require the same evidence. Neither
form runs the predicate, allocates storage for the fact or changes
the base type's ownership rules. The explicit call to `validPattern`
does the runtime work for dynamic input.

Reuse a fact only while it remains true. A shared borrow protects
the checked bytes. A refill invalidates facts about the old contents.
If branches rejoin, carry forward only facts that hold on every
path reaching that point.

## A stronger guarantee to investigate

The validator defines the policy. A bug in `matches` can still admit
a trailing line feed. To catch that bug, the checker needs an
independent account of what `matches` means.

```text
fn matches(line: Bytes, pattern: Bytes) -> Bool
    ensures result == contains(line, pattern)
```

Define `contains` independently of the search algorithm. Some starting
offset must fit the whole pattern, and every byte at that offset must
equal its counterpart. An empty pattern fits at offset zero. Only
`search` requires a nonempty pattern.

The equality in `ensures` matters. A promise that a true result
identifies a real match would let `matches` always return false.
The caller needs the reverse direction to rule out a line feed.

The [original Dafny experiment](../research/general-refinements.md)
needed help to verify this stronger promise. The outer loop must rule
out every earlier start. The inner loop must remember that every byte
before `i` matched. Keep this as a test of automatic inference.
Leave the stronger promise out of the pilot until the compiler can
check it without handwritten proofs.

## When automatic checking fails

Limit the work the checker spends on each function. Cache successful
checks. Reuse a result only if the function body, relevant contracts
and predicate definitions, target arithmetic, checker version and
settings still agree.
The [Flux measurements](../research/automatic-refinements.md)
show why reuse matters when editing one function.

Distinguish a demonstrated violation from a fact the checker could
not establish, including exhaustion of its work limit. Point to the
use, the required condition and the relevant facts. For example,
removing the guard leaves `validPattern(pattern)` unknown. Passing
an empty literal violates the nonempty requirement.

Follow [ADR 0032](0032-compile-time-enforcement.md)
and reject an unproved requirement. A programmer can make a relation
clearer in ordinary code or write an explicit check with a failure
path. Never add a hidden runtime test.

## Checked paths

[ADR 0033](0033-checked-paths.md) defines a refinement that ties a
name to a scope. A compiler could also infer the spelling from the
parts. Suppose a writer has checked a directory component and
a filename stem. It writes the directory, a slash, the stem and
`.log` into a caller's buffer. If the compiler can infer which bytes
the writer stored, it can derive the [Logs rule](0029-scoped-io.md)
without scanning the completed name.

Keep scope and grant identities distinct. Proof of a spelling
cannot supply a grant. The host still checks confinement and access
on every open. The writer still has to handle insufficient space.

## Prototype checks

1. Reject an invalid index at the read. Run a separate behavior test
   for the skipped offset. A checker that supports the stronger
   contract should reject the skipped offset at the final `false`.
2. Accept both forms after the guard in `main`. Remove it and reject
   the direct call at its argument and the typed binding at its
   assignment. Restore it and expect one validation in both cases.
3. Prove the [log writer's byte layout](0286-assembled-paths.md).
   Reject an unchecked stem. Count checks of the components and the
   completed name separately.
4. Measure clean and incremental checks. Edit a loop body while
   preserving its contract, then weaken that contract. Compare which
   callers need checking again. Change the predicate and compare
   cached results with a clean check. Force a work limit failure
   and check that the diagnostic reports an inconclusive result.

## Literal inputs

Run `cargo test --locked literal_predicates`. The [literal program](../../tests/programs/literal-pattern.alu)
uses a typed binding, a struct field and a call on the bytes of a text
literal. The compiler checks the predicate with the interpreter after
checking every function body. The native program contains neither the
predicate nor its helper. A separate test uses the pilot's own
`validPattern` and `matches` functions.

The compiler follows copies and joins. In [merged-pattern.alu](../../tests/programs/merged-pattern.alu),
`choose` returns the input on one branch and a literal on the other.
The guard proves the dynamic branch. The interpreter checks the
fallback at compile time. The same rule applies to `match` arms.
Run `cargo test --locked merged_predicates` for all 16 pairs of
guarded inputs, unchecked inputs, valid literals and invalid literals.
An [unchecked branch](../../tests/programs/merged-unchecked.alu)
still fails at the return.
[Invalid literals](../../tests/programs/literal-invalid.alu) report the
predicate, the rejected bytes and the use that requires them.

The evaluator allows scalar operations, byte lengths, slices, reads
and direct calls. It charges for frame slots, blocks and instructions.
Each caller has 4,096 steps for literal checks and up to 31 active
frames. A budget failure or an unsupported operation leaves the check
inconclusive. Use an explicit guard with a failure path in that case.
The compiler reevaluates literals on every check, including when it
reuses arithmetic proofs. This catches edits to a predicate's helpers.

## Returned byte views

In [returned-pattern.alu](../../tests/programs/returned-pattern.alu),
search for `-> Pattern`. The guard in `choose` proves the early return.
The compiler evaluates the fallback literal. The handler and callback
both promise the same predicate. The caller can pass either result
to `display` without another check.

The promise follows the declared result type. Changing `request` to
return plain `Bytes` removes the fact at its callers. Changing the
handler alone breaks its agreement with the operation. Two aliases
for one predicate agree. Two different predicate functions do not.

The result keeps its original borrow. A write to the array before
`display(checked)` fails. A write after that call is legal and the
next view needs a fresh guard. Run `cargo test --locked returned_predicates`
for both engines, provider mismatches, the [unchecked return](../../tests/programs/return-unchecked.alu)
and edits with a warm cache.

## Immutable names for one view

In [predicate-alias.alu](../../tests/programs/predicate-alias.alu),
search for `valid(`. The first guard checks `x` before the function
returns it under another name. The second checks `backup` before
returning `other`. Each pair names one immutable view. The compiler
uses one local for the view and records a read at each binding.

A guard on [a choice of two views](../../tests/programs/predicate-alias-join.alu)
proves the predicate for the selected value alone. Even an unused
[binding after a write](../../tests/programs/predicate-alias-stale.alu)
reads the stale view and fails. Run `cargo test --locked predicate_alias`
to compare diagnostics after edits and generated C with and without
the extra names.

## Repeated literals

Search [literal-repeat.alu](../../tests/programs/literal-repeat.alu)
for `Token`. The two spellings `b"abc"` and `b"a\x62c"` give `valid`
the same input. Charge the caller once for that evaluation. The
`Header` annotation still requires a call to `header`. Each caller
starts with a fresh budget and an empty table. Keep the span of each
use so that [both rejected literals](../../tests/programs/literal-repeat-invalid.alu)
get a diagnostic after an edit to `permitted`.

Run `cargo test --locked literal_predicates`. To compare with the
release compiler at `708436a`, save that binary as `/tmp/before` and run

```sh
cargo build --locked --release
python3 docs/research/pilot/literals.py /tmp/before target/release/alunan
```

With two equal 128-byte inputs, the second call used to exhaust the
4,096-step budget. The compiler now accepts the program. Both versions
run out of steps with two different 128-byte inputs. For equal 96-byte
inputs, median warm check time over 21 runs on the M4 Pro was 4.14 ms
before and 4.18 ms after. The change saves proof steps. The timings
give no reason to persist these answers across commands.
