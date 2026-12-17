# 1002. Show the owner of a live loan

## Question

Which `state` would a write in `claim` change while `ready` still needs
the old bytes?

```sh
rg -n 'fn ready|fn claim|ready\(data|state\[task\] =' examples/task-graph/src/schedule.alu
rg -n 'fn use_at|origin\.owner\.local|owner declared here' src/adr_0060_loan_analysis.rs
rg -n 'binding_sites|parameter_sites|BoundName|fn array_owner' src
rg -n 'fn original_span|fn location\(' src/adr_0007_explicit_effects/sources.rs src/adr_0067_modules.rs
```

Both functions have a parameter named `state`. Follow the second argument
of `ready` back to the mutable slice in `claim`. In a copy of
[the scheduler](../../examples/task-graph/src/schedule.alu), replace
lines 39 and 40 with these three lines.

```alu
        let saved = &state[0..state.len()];
        state[task] = State.Running.marker();
        if marker == State.Pending.marker() && ready(data, saved, task, reference)? {
```

## Decision

Keep the conflicting write as the primary error. Add the owner's
declaration after the later use and the start of the borrow. Any guard
evidence still follows those labels. The call reads `state` through
`saved`, so moving the write above the call invalidates a live loan.

[Lowering](../../src/adr_0036_compiler_architecture/lower.rs) records
the binding span by local ID. The [parser](../../src/adr_0062_parser_architecture/grammar.lalrpop)
pairs each bound name with its byte range. The resolver carries parameter
and capture ranges in declaration order. This adds source positions to
the compiler's internal data. It lets lowering identify the right name
even when a comment separates the name and its type or another function
has a parameter with the same spelling.

Follow `origin.owner.local` into
[`Loan::use_at`](../../src/adr_0060_loan_analysis.rs).
For a mutable subslice, `Body::array_owner` follows its parents back
to the array. The borrow label still points to the slice expression.
The compiler skips the declaration label when the owner has no recorded
binding. It discards the binding map before execution. The loan rules
and proof inputs stay the same.

## Check the saved file

In the edited package, `alunan check --locked` exits 2.
`alunan check --locked --json` exits 1. Both identify the same four
ranges in `src/schedule.alu`. Lines and columns start at one.
[JSON byte ranges](0700-check-diagnostics.md) start at zero and exclude the end.

| Label | Line and column | Bytes | Source |
| --- | --- | --- | --- |
| Conflicting write | 40:9 | [1269, 1280) | `state[task]` |
| `this use still needs the bytes` | 41:48 | [1354, 1389) | `ready(data, saved, task, reference)` |
| `borrow starts here` | 39:21 | [1237, 1259) | `&state[0..state.len()]` |
| `owner declared here` | 32:27 | [923, 928) | `state` |

With `// café 🌊` on a new first line and CRLF throughout, the
declaration moves to bytes [969, 974). Put `let info = "é🌊"; `
before the write on the same line. Vim underlines 11 bytes at byte
column 30 on line 41. The language server reports the same start at
line 40, character 26 in zero-based UTF-16 coordinates.

Move the write back inside the `if` body, after the last use of `saved`.
The check succeeds. Saving the repair clears the underline and the
location list in [Vim](0701-saved-diagnostics.md).

Use `cargo test --locked --test check_json loan_owner` to compare the
[edited module](../../tests/check_json.rs) with a clean check. Follow
`Sources::original_span` to `Original::location` for the translation
of each label back to the file before module names were rewritten.
