# 1206. Check grammar edits and the values operators produce

## Can the session check subtract a later start time from an earlier reading?

```sh
rg -n 'authorize\(|now < start|let start = sessions' examples/issue-auth/src/lib.alu examples/issue-auth/tests/caller/src/main.alu
rg -n '^(Expr|Conjunction|Compare|Sum):' src/adr_0062_parser_architecture/grammar.lalrpop
rg -n 'fn branch\(|Kind::Or' src/adr_0036_compiler_architecture/lower.rs
```

The [caller](../../examples/issue-auth/tests/caller/src/main.alu#L54)
passes the reader's header to [`authorize`](../../examples/issue-auth/src/lib.alu#L37).
The guard reads `now < start || now - start >= 300000000000u64`.
The [grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop#L370)
puts the subtraction inside the second comparison. Follow `Kind::Or`
in [`branch`](../../src/adr_0036_compiler_architecture/lower.rs#L472).
If the clock went backwards, the first comparison sends control
directly to `return Role.Denied;`. Only the other path subtracts.
A search for the subtraction finds the guard. The grammar alone cannot
tell a reader which operands execute.

## Decision

Pair the [v1 grammar](../reference/grammar.md) with two checks. Edit a
real application to test acceptance and source locations. Use a standalone
program with visible calls to test grouping and evaluation. Both checks
run through the [existing commands](0058-tooling-defaults.md).

```sh
ALUNAN="$PWD/target/debug/alunan" python3 -B tests/conformance/grammar/run.py
```

### Which comma can the line search omit?

```sh
rg -n 'report\(line, pattern\)|match visitLines|Ok\(true\) =>|out of memory' examples/line.alu
rg -n 'ParenList|BracedList|^Pattern:|^Arguments:' src/adr_0062_parser_architecture/grammar.lalrpop
rg -n 'report\(line, pattern\)|Ok\(true|out of memory' tests/conformance/grammar/acceptance.py
```

In [`visit`](../../examples/line.alu#L20), the call to `report`
accepts a final comma. In [`main`](../../examples/line.alu#L59),
`Ok(true)` takes one pattern. A comma after `true` is an error.
The comma after the last arm belongs to
[`BracedList`](1001-language-audit.md) and can be omitted.

The [generator](../../tests/conformance/grammar/acceptance.py) replaces
one unique fragment per edit. A rename can break the search. Keeping
the search beside the expected diagnostic shows which caller changed.
The generator removes `«` and `»` before it saves each source.
It counts encoded bytes between and before the markers, including both
bytes of `é` in the leading comment. Adjacent markers specify an
insertion point. Two incomplete bindings in one arm must produce two
[diagnostics](0700-check-diagnostics.md) in source order.

The tests compare each report with the current message and byte range.
The messages can change. For example, a comma after `Free<A>` in
`needs` points at the first `if` in the body. The next `{` can start a
[refinement type](../../src/adr_0062_parser_architecture/grammar.lalrpop#L197).
An improved diagnostic should update that case.

The [formatter](0350-source-formatting.md) must remove the extra
indentation in accepted files and leave malformed files byte-for-byte
intact. This agreement covers the selected syntax errors. Removing the
`?` from `Output.line(line)?;` still parses. Only the checker rejects
the unused result. Each command has a 120-second limit.

### Why compare the printed calls?

```sh
rg -n 'trace\(|even\(|selected' tests/conformance/grammar/precedence.alu
rg -n 'formatInto|grouped|PATH|build' tests/conformance/grammar/precedence.py
```

In the [program](../../tests/conformance/grammar/precedence.alu),
`20 - 6 - 2` gives 12. The product term gives 2 because integer
division truncates before multiplication. The first comparison succeeds
at 14. The disjunction skips the entire conjunction and prints
`selected`. Grouping `2 * trace(4)` as the divisor changes the term
to 1. The sum is now odd, so the program compares 10 with 12 and skips
the write of `selected`.

| Source | Lines on stdout, in order | Exit |
| --- | --- | --- |
| Original | `20`, `9`, `4`, `14`, `selected` | 0 |
| Parenthesized divisor | `20`, `9`, `4`, `13`, `10`, `12` | 0 |

The [test](../../tests/conformance/grammar/precedence.py) substitutes
the current [decimal formatter](../../src/library/formatInto.alu)
for its import. The import selects native tools under `alunan run`.
Substitution keeps both engines on the same standalone input but skips
module resolution. The test clears `PATH` for the interpreter, then
builds and runs a separate native executable. Both share the parser and
lowering. Comparing each output with the table catches a shared grouping
error even if the engines agree.
