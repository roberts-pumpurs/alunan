# 0246. Run reviewed project rules on checked discards

Status: Proposed

Primary scope: [Compiler and tooling](README.md#compiler-and-tooling).

## Question

Why does the WebSocket client lose a diagnostic when a write fails?
Would a local effect named `Stderr` trigger the same rule?

```sh
rg -n 'fn fail|discard Stderr.line' examples/websocket/src/bin
rg -n 'lost_diagnostic|lint_v1|load8_u' tests/lints
rg -n 'Fact::Discard|line_output|lint_line' src/adr_0036_compiler_architecture/lower.rs src/adr_0231*
```

[The client](../../examples/websocket/src/bin/command/mod.alu) returns
the original exit status even if printing the error fails.
[The rule](../../tests/lints/team/lost_diagnostic.wat) marks a record
when byte 0 is 2 and byte 1 is 1. Read the
[byte table](0229-extensible-lints.md#write-a-rule) to see why those
numbers mean an unhandled `Result` from the standard error line operation.
Follow [line_output](../../src/adr_0231_default_lints.rs) to the resolved
operation. For a modular program, the operation must belong to the
toolchain. A local effect with the same spelling gets tag 0.

## Decision

Use the [version 1 policy](../../tests/lints/policy.toml) and the discard
records in [ADR 0229](0229-extensible-lints.md). Keep the example outside
the WebSocket package so a fresh checkout needs no approval to lint it.
The [CLI tests](../../tests/lint.rs) use those exact files.

To try the rule in a copy, start at the repository root.

```sh
cargo build --locked
alunan="$PWD/target/debug/alunan"
work=$(mktemp -d)
mkdir "$work/client" "$work/base64"
cp -R examples/base64/src examples/base64/alunan.toml "$work/base64/"
cp -R examples/websocket/src examples/websocket/alunan.toml examples/websocket/alunan.lock tests/lints "$work/client/"
cd "$work/client"
"$alunan" lint inspect
```

Read the policy and WAT before you approve them. Inspection prints the
computed module hashes without running the rules. A stale pin withholds
the trust ID and exits 2. After review, set `ALUNAN_LINT_TRUST` outside
the checkout to the reviewed ID. Run `"$alunan" lint --bin client --locked`.
Expect exit 1 and `deny[team/lost_diagnostic@1.0.0]` at
`src/bin/command/mod.alu:93:5`. Add this line directly above the discard.

```text
// lint-expect team/lost_diagnostic because the exit status already reports failure
```

The same command exits 0. Remove the write and keep the comment.
The unused expectation now fails lint with exit 2.

## Execution limits

[Policy loading](../../src/adr_0231_default_lints/policy.rs) checks pins
even for disabled rules. It requires a semantic version for each rule.
An enabled rule needs approval for the exact policy bytes. A supplied
approval must match even if the policy no longer enables a rule.

[The interpreter](../../src/adr_0231_default_lints/wasm.rs) parses WAT
with `wast`, checks sections and instructions with `wasmparser`, and
validates each enabled module once with Wasmi. Each nonempty function
gets a fresh instance with no imports and one fixed 64 KiB memory.
The rule sees four bytes per discard. It cannot see the diagnostic text,
follow a helper call or distinguish two user effects.

Wasmi uses portable loop dispatch so a long scan does not grow the
native call stack. It limits calls to depth 64 and the value stack to
1 MiB. The budget is 1,024 units plus 128 per discard. Each operator
costs one unit. Wasmi also charges one unit per eight local variables
it initializes, rounded up. This is stricter than the operator count
in ADR 0229. If the budget runs out, lint discards all findings and
exits 2. It never retries with a larger budget.
