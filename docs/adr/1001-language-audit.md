# 1001. Share the comma rule for enum variants and match arms

The [language audit](../research/language-audit.md) identified 91 enum
declarations and 206 matches that can share one parser rule.

## Which header does the issue tracker send for `Status.Bad`?

Search the [issue tracker](../../examples/issue-http/src/header.alu) for
the status declaration and the match that selects the first line.

```sh
rg -n 'enum Status|match status|Status\.Bad|copyBytes\(line' examples/issue-http/src/header.alu
rg -n 'BracedList|OwnedFields|Statement::Split|p\.arm\(' src/adr_0062_parser_architecture/grammar.lalrpop
rg -n 'declare_enum|variants\.is_empty' src/adr_0043_refinement_aliases.rs
rg -n 'missing match arm for' src/adr_0020_pattern_matching.rs
```

`Status.Bad` selects `HTTP/1.1 400 Bad Request`. Follow the capacity
check before the first copy. A short destination returns `HeaderError.Full`
without writing the line. The final variant has no comma. The final
arm has one. Neither choice changes which bytes the caller receives.

## Decision

The [grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop)
uses `BracedList<T>` for variants, arms, field selections and complete
record splits. Each item followed by a comma joins the list in source
order. A last item without a comma is optional. This preserves the
order of variant tags and arm tests. The `Arm` action still registers
the pattern span and the end of the body with `p.arm`.

Why keep a separate rule for braces? In `let { pattern, file, ..last }`
the parser must recognize the comma after `file` before it sees the
remainder. Reusing the parenthesized list's `TrailingList<T>?` gave
LALRPOP two reductions after a name and a comma. The braced rule shares
the same prefix with the remainder production. Follow `PlainLet` to see
where `..last` gets its own binding. Record constructors and declarations
still require at least one field.

An empty list reaches the checker. Requiring a first item in the parser
would lose the diagnostic that names the first missing match arm.

## Checks

Run the [audit commands](../research/language-audit.md#reproduce-the-audit)
with the revised compiler. Compare all four final-comma combinations in
`header`. Require the 201 reply before the 400 reply, one of each,
and identical generated C across spellings. Evaluate the matched expression
once and run only the selected arm. Leave payload moves, effects and
cleanup in the existing checker and lowering paths.

An empty enum must still fail in
[`declare_enum`](../../src/adr_0043_refinement_aliases.rs).
An empty match must still name `Status.Ok` in
[coverage](../../src/adr_0020_pattern_matching.rs). Removing only the
last arm must name `Status.Bad`. Reject duplicate variants, a missing
separator, a doubled comma, a second move and missing output authority.
The [formatter](../../src/adr_0350_source_formatting/source/parse.rs)
must preserve the writer's final commas and leave malformed input intact.

The revised parser passed the 18 positive and 18 negative cases. A
separate comparison with `18b0b160` matched diagnostics and formatting
on 38 sources. The 17 accepted programs produced identical IR and C.
No caller needed a syntax change.
