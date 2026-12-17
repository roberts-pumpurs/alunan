# 0181. Extract every step of a checked function

Accepted for the [Lean export](0100_formal_verification/0102-lean.md) subset.

## Question

When two writes have the same payload and reply, did the handler run
twice? Which call made each request?

```sh
rg -n 'report|Output.line' examples/line.alu
rg -n 'Duplicate|MachineChecks' tests/lean.py
rg -n 'origin|events|recorded|corresponds' src/adr_0102_lean/machine.lean
target/debug/alunan dump-lean --machine --item report --assume matches --assume Output.line examples/line.alu
```

Look up each edge's function, block and offset in the emitted source
map. A reply executes at the handler exit. Follow the site on the
reply to find the original request. A loop can visit the same site
many times, so keep the position in the path too.

## Decision

Append a [machine](../../src/adr_0102_lean/machine.lean) to the
ordinary Subject module. Supply input values, assumption answers and
a fuel bound to `Subject.machine`. Invalid entry returns none. Every
instruction and exit records its full starting machine and resulting
state. This keeps local values, suspended callers, answers and history
available at each step. A running endpoint means fuel ran out.

Use [step](../../verification/Alunan.lean) directly. Lean checks
that every recording follows those transitions, every finite execution
has a path and every path is an execution. Concatenating the new events
in order reconstructs the history after the initial prefix. Projecting
the endpoint gives the same answer as Program.run for all arguments
and fuel. Dumping the module alone does not run Lean.

Recording keeps intermediate states alive. Use it when the property
needs those states. This single actor view makes no atomicity claim,
hides no internal steps and adds no worker model. [Selectors](0185-operation-selectors.md)
check coverage for installed operations. Summaries still need the
[invisibility check](0100_formal_verification/0104-machines.md).

## Check

Run `python3 -Bu tests/lean.py`. The duplicate write mutation preserves
the return value and violates the one-request property.
[MachineChecks](../../verification/MachineChecks.lean) finds both
requests and both replies in order, distinguishes their origins and
checks the running prefix after one step.
