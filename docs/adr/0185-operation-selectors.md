# 0185. Account for installed operations across the graph

Accepted for [single actor machines](0181-machine-paths.md).

## Question

If `Output.line` always returns a broken pipe, would the observer
notice a second call after the first `?`?

```sh
rg -n 'Output.line|BrokenPipe' examples/line.alu
rg -n 'candidates|indexed|located|select ' src/adr_0102_lean/machine.lean
rg -n 'coverage|ambiguous' verification/{Selectors,MachineChecks}.lean
```

Look up the installed caller and handler numbers in the emitted graph.
Use the instruction map for the source range. Both specializations of
`report` point to the same source, but use different handlers.

## Decision

Enumerate every installed call of the named operation in definition,
block and instruction order. Keep the caller, block, offset, operation
and handler in each site. Lean proves every such call is listed and
every listed site resolves to the corresponding instruction. This
includes instructions absent from a recorded execution.

Select by installed definition and operation. Require exactly one match.
Keep action names and the expected site list in a separate
[proof](../../verification/Selectors.lean). Prove the list equals the
entire enumeration, including other specializations. A duplicate needs
an explicit coverage decision even when the handler always fails.
Assumed calls have no installed handler and use separate events.

Instance numbers belong to the exported graph. Reordering definitions
or inserting instructions may require reviewing the projection. A
source line change by itself has no effect. Coverage checks where calls
can originate. Use the [path theorem](0181-machine-paths.md) to reason
about visits and order.

## Checks

Run `python3 -Bu tests/lean.py`. The two installed handlers each have
one site. Duplicating the call produces four sites, makes both selectors
ambiguous and leaves the broken pipe return unchanged.

Run `cargo test --locked stream_reports_match_whole_input` on macOS.
The native harness splits a 20-byte input after each byte and compares
both commands with a whole-input search. A read error must retain
completed writes and skip the pending suffix. EOF must report a matching
suffix. This test exercises allocation and mutable input buffers outside
the Lean export.
