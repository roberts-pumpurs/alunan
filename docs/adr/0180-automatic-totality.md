# 0180. Prove totality for a checked function

Accepted for the [Lean export](0100_formal_verification/0102-lean.md)
subset on the macOS verification host.

## Question

Does `distance` return a representable word for every pair of inputs?
Which inequality allows the subtraction in each branch?

```sh
rg -n 'fn distance|return y - x|x - y' tests/programs/obligations.alu
rg -n 'fuel|entry|returns' src/adr_0110_verification/obligations.rs
rg -n 'ble|omega' src/adr_0110_verification/discharge.lean
target/debug/alunan prove-lean --item distance tests/programs/obligations.alu
```

The [generated theorem](../../src/adr_0110_verification/obligations.rs)
quantifies over the input range. Follow `Program.run`, `step` and
`Binary.eval` in the [semantics](../../verification/Alunan.lean) for
the branch and subtraction checks. Read the proof together with the
graph from `dump-lean --item distance` on the same input and target.

## Decision

`prove-lean --item NAME` checks the ordinary source rules first. It
prints an editable Obligations module on stdout. The offline runner
compiles it with the exported Subject, checks the exact proposition
and [audits](../../verification/Audit.lean) the transitive axioms.
Only propext, Classical.choice and Quot.sound are allowed. The command
reports the axioms used on stderr. A proof failure exits with status 2
and reports the source, instruction map and open Lean goals. Redirect
stdout to `Obligations.lean` to keep the proof for further work.

For a closed deterministic function, prove that every valid input has
some finite execution returning a valid value of the declared type
with no events. The graph supplies a candidate fuel bound by counting
each instruction, exit and called body at each call site. Lean reduces
the actual graph and checks branch conditions and arithmetic. Counting
steps incorrectly can leave an open goal. It cannot establish a false
result. For [counting loops](0184-counted-loops.md), try induction.
Other cycles leave the fuel witness to the author.

Accept unsigned, Boolean, unit and byte slice parameters. Check every
byte and the target length bound. Splitting a list into empty and
nonempty cases helps with a first-byte read but can multiply goals
for functions with many inputs. Arithmetic automation can also leave
goals open. A valid return alone says nothing about the intended
answer. The [matcher](0100_formal_verification/0103-obligations.md)
still needs its independent occurrence specification and loop proof.
Required package proofs continue to run on check, build and run.

## Checks

Run `python3 -Bu tests/obligations.py`. Check two successive calls
at wasm32 width and an indexed read after a length test. Reverse
the branch in the exported distance graph. The graph remains well
formed but the same proof must leave the subtraction goal open with
both inputs visible. The counting loop must fail if the increment becomes zero.
