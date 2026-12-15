# What changed for callers?

An agent fixes an error in `splitAt` by editing its result type.
Every caller now compiles. Did the agent remove a promise?

```diff
- { left: &mut [u8] | left.len() == mid }
+ { left: &mut [u8] | mid <= left.len() }
```

Yes. For a four-byte buffer and `mid = 2`, the new declaration allows
three bytes on the left. A caller can still read the first two bytes.
Passing the whole view to a writer could now write an extra byte.
This example shows what the signature permits. To see which bytes
the program actually writes, follow the return and the writer.

## Proposed command

Keep [ordinary checking](../adr/0057-contract-diagnostics.md) independent
of Git. Let a reviewer request a comparison against a specific revision.

```sh
alunan check --contract-diff HEAD
```

Compare that revision with the saved working tree, including unstaged
edits. In CI, pass the merge base commit instead. Print the resolved
revision and the source locations of both declarations. Never use the
[last successful build](../adr/0038-cache-lifetime.md) as the baseline.

Suppose one caller reads the first byte and another reads the prefix.
Both still pass. Here is the proposed report.

```text
splitAt   weaker result
  old     left.len() == mid
  new     mid <= left.len()
  now allowed   buffer.len() = 4, mid = 2, left.len() = 3
  checked callers   2 passed, 0 failed
```

If a caller also requires the exact length, show the failed use and
link it to this change. Count only callers in the checked program.
An external client can lose a guarantee even when that count is zero.

I would report changes by default. Fail the command if the current
program fails or the compiler cannot read and check the requested
baseline. Let library authors opt into stricter checks in CI.

```sh
alunan check --contract-diff v1.0 --preserve-public
```

In this mode, fail if the compiler cannot establish that the public
contract still holds. Distinguish a known break from an inconclusive
comparison. Keep both modes read-only. An intentional API change is
a source edit that a reviewer can see in Git.

## What the compiler would compare

Match declarations by qualified name. Show a rename as a removal and
an addition until the compiler has evidence to pair them. For the
same underlying types, ask whether an old caller can still rely on
each part of the declaration.

| Part | Requirement for preserving the old contract |
| --- | --- |
| Inputs | Every previously legal argument still passes. Rejecting `mid == 0` breaks that promise. |
| Results | On those old inputs, every newly permitted result meets the old guarantee. |
| Effects | The call requires no additional effects. Adding `Stall` loses a termination guarantee. |

Run the test in reverse to distinguish equivalent contracts from
stronger ones. If both directions fail, show what each version permits
that the other forbids. If a proof reaches its work limit, say which
question remains open. Use the same target and proof settings for both
revisions. Leave changed ownership, lifetimes and error types for
review until the compiler can check their compatibility.

The compiler also needs the definitions behind the signatures.

```sh
rg -n 'SearchPattern|validPattern|fn matches|fn search' examples/grep.alu
```

Follow `search` through the `SearchPattern` alias to `validPattern` and
then `matches`. An edit to the matcher can change which inputs qualify
without changing a single signature. Revisit the [predicate dependencies](../adr/0037-incremental-compilation.md)
and report an unresolved change if the checker cannot compare their
meaning. Ordinary body edits that preserve a contract can still change
behavior. Keep tests for which lines grep prints.

## Two experiments you can run

The [Python prototype](contract_diff.py) tests two parts of the
proposal. It uses the [existing length model](refinement-inference.md)
and the [grep grammar](complexity/pilot.lark).

```sh
uv run --script docs/research/contract_diff.py
```

Z3 compares result promises in both directions for every valid
`mid` and buffer length in the unsigned 64-bit model. It checks each
guarded read separately. The last column lists previously justified
reads that lose their proof.

| Old promise | New promise | Relation | Reads lost |
| --- | --- | --- | --- |
| Exact left length | Also nonempty when `mid > 0` | Equivalent | None |
| Exact left length | At least `mid` | Weaker | None |
| At least `mid` | Exact left length | Stronger | None |
| Exact left length | Nonempty when `mid > 0` | Weaker | `left[i]` under `i < mid` |
| Exact left length | Exact right length only | Incomparable | Both left reads |

The script also checks that only the new promise in the second row
permits the three-byte example above. With the solver work limit set
to one, that comparison returns `unknown`. The experiment models
declarations directly. It does not parse refinements or prove that
a particular body meets them.

```sh
uv run --script docs/research/contract_diff.py fb67d83 b1c05f6
uv run --script docs/research/contract_diff.py 'b1c05f6^' b1c05f6
```

The first comparison reports `main +Stall` and `search +Stall`.
Both declarations changed, so `main` already accounts for the new
effect of `search`. The second comparison reports no named effect
changes when grep switches to lexical cleanup. Omit the second
revision to compare with the saved pilot.

This mode compares the spelling of named effects as sets on the
pilot's top-level functions. It ignores order and does no type
resolution or caller checking. A rename such as `Diverge` to `Stall`
appears as one removal and one addition.
