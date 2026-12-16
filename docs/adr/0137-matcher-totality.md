# 0137. Prove the line matcher terminates and finds every occurrence

Status: Accepted for the checked IR prototype

## Question

Can the matcher miss the last possible starting position and suppress a
write? For example, does a search for `bc` in `abc` reach the output
handler with the whole line?

```sh
rg -n 'fn matches|while start|while i|Output.line' examples/line.alu
rg -n 'def contains|theorem inner|theorem outer|theorem installedCorrect' verification
cargo build --locked
target/debug/alunan dump-lean examples/line.alu --item matches
ELAN_TOOLCHAIN=leanprover/lean4:v4.36.0 python3 tests/lean.py
```

The [outer loop](../../examples/line.alu) includes the final offset.
At offset zero, the first byte differs. At offset one, both bytes
agree. The [installed handler proof](../../verification/Installed.lean)
requires a single request containing `abc`. Under BrokenPipe the caller
receives that error. Under Sink it receives `Ok(true)`. Both handlers
are part of the checked graph.

## Decision

Specify [occurrence](../../verification/Occurrence.lean) independently
of the loop bounds. There must be a natural number offset such that
the offset plus the pattern length fits in the line and every pattern
byte equals the corresponding line byte. An empty pattern occurs at
offset zero. The command separately rejects empty patterns.

Require the Boolean result to agree with occurrence in both directions.
For every representable line and pattern, require a finite return and
the same final value and trace after every reachable prefix. A stuck
state cannot step to a return. Exclude an infinite sequence of steps
explicitly. The number of steps can depend on the input.

The [reference model](../../verification/MatchModel.lean) tests whether
the pattern is a prefix of any suffix of the line, including the empty
suffix. Its own theorem proves the specification for lists of natural
numbers. A separate theorem connects the checked function's result to
the model for all valid byte inputs.

## How to follow the proof

The [matcher proof](../../verification/Matcher.lean) executes short
sequences of instructions in the [step library](../../verification/Alunan.lean).
Follow `atLoop` to see which slots must survive each iteration.
The outer guard reads slot 7. The inner guard reads slot 14. Slots
0 and 1 retain the original inputs. Other temporaries may hold any
values. Each transition supplies their actual new contents.

| Loop | Fact at entry | What decreases |
| --- | --- | --- |
| Inner | The candidate fits and the first i bytes agree. | The number of pattern bytes left to compare. |
| Outer | Every offset below start has failed. | The number of candidate offsets left, including the final one. |

A mismatch proves the current offset cannot work. It also proves the
pattern is nonempty, so incrementing the start fits in usize. An empty
pattern takes the success edge before either byte read. A longer pattern
exits before subtraction. Every index and addition has a bound in the
proof.

The [test driver](../../tests/lean.py) checks the matcher as definition
zero in its own export and as definition three in the two-handler export.
It supplies these indices in a temporary `MatcherTarget` module.
The installed proof follows the root's actual calls to that definition
under both bindings. A change to block order, slot numbers or instruction
counts can require edits to the transition lemmas. The specification
contains none of those numbers.

## Evidence and limits

Lean 4.36.0 checks the native matcher and both native and wasm32-wasip2
exports of the [handler driver](../../verification/handlers.alu.in).
The driver replaces the command so it needs no argument or allocator
provider. The proof covers all inputs representable at the selected
width. It uses no supplied matcher result or output reply. A miss
produces no request and returns `Ok(false)`. A hit produces one
request and the selected handler determines the result.

The strict guard mutation fails the proof and both execution engines
miss the exact match of `a` with `a`. A constant-false implementation
[proves the forward implication](../../verification/ForwardOnly.lean)
because it never reports a hit. Lean rejects this proof for the required
equivalence and proves the implementation disagrees with the model.

The result concerns the checked graphs. It assumes correct lowering,
export and primitive semantics. It covers neither the stdin loop nor
terminal delivery. Execution comparisons test the interpreter and native
backend on specific inputs. The proof adds no production dependency.
