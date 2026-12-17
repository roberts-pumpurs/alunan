# 0231. Warn when a copied operand hides a mistake

Status: Proposed

Primary scope: [Compiler and tooling](README.md#compiler-and-tooling).

## Question

Does the WebSocket server overwrite the frame length before sending it?

```sh
rg -n 'fn prefix|head\[1\] =|sendAllBefore' examples/websocket/src/frames.alu
rg -n 'Statement::Store|Kind::Binary|Kind::Name|Op::Copy' src/adr_0036_compiler_architecture/lower.rs
```

Read [`prefix`](../../examples/websocket/src/frames.alu) through the
call to `sendAllBefore`. The three writes to `head[1]` belong to
different length cases. Each path takes one. Search finds every write
but cannot tell which ones execute together.

## Decision

Add three default warnings to the `alunan lint` command proposed in
[ADR 0229](0229-extensible-lints.md). Keep `alunan/redundant_discard`
at `warn` and `alunan/discarded_result` at `off`. The
[research and mutation results](../research/clippy-and-dylint.md) show
why a checked program can return success after two copy errors.

1. Ship `alunan/self_comparison` and `alunan/self_assignment` together.
   For a built-in comparison of two bare names for the same integer
   binding, label both reads. Include Boolean equality and inequality.
   Say that `end != end` is always false and ask which bound was
   intended. For plain `end = end;` on a
   mutable integer or Boolean local, label the source and destination.
   Say that `end` keeps its old value. Skip calls, fields, indices,
   floats and compound assignments.
2. Ship `alunan/overwritten_byte` next. Require adjacent simple assignments
   in one source block, the same local byte array, equal literal indices
   and two literal byte values. Label the second target and point back
   to the first. Ask the author to check the index. Never pair branches
   or cross another statement.

In [lowering](../../src/adr_0036_compiler_architecture/lower.rs), keep
the binding identity before a mutable read creates a copy. Retain the
written operands, types and original spans for these built-ins only.
The proposed extension records describe discards and cannot express
these rules. Keep [required checks](0058-tooling-defaults.md) unchanged.
Report findings only after all checks and required proofs pass.

## Consequences

The agent can follow both labels back to the program. It still has to
read the loop or wire format to choose the right value. Give no edit
for the three new rules. A constant replacement could hide the missing
check. Limiting the byte rule to neighbors misses writes separated by
unrelated code and avoids guessing what aliases or callbacks observe.

Run the [header mutations](../research/clippy-and-dylint.md) as acceptance
tests. Expect two independent warnings when the cursor update and its
check both use `end` twice, even though the program exits 0. Expect
none for `prefix`. An out-of-bounds index must still fail before linting.

## Prototype

Run `alunan lint header.alu` for the research example. In the WebSocket
package, run `alunan lint --bin client --locked`.

The prototype uses the same selection, targets, locks, and required
proofs as `check`. After they pass, it runs the four default rules on
each selected crate, including uncalled functions. It skips dependencies
and roots added only for proofs. Warnings go to stderr and leave the
exit status at 0.

Only a single-line direct call after `discard` and horizontal space
gets a suggested replacement. No rule edits source. The prototype
leaves `discarded_result` off and has no rule levels, exceptions, or
extensions. It exits 2 for `lint inspect`, `ALUNAN_LINT_TRUST`, a whole-line
`lint-expect` directive, or a `lints/policy.toml` beside the project lock.
A standalone file ignores nearby project policy.
