# 1001. Share the comma rule for enum variants and match arms

Proposed for the compiler lane. The [Wave 8 audit](../research/language-audit.md)
tests the current compiler. It leaves the grammar and callers unchanged.

## Which header does the issue tracker send for `Status.Bad`?

Search the [issue tracker](../../examples/issue-http/src/header.alu) for
the status declaration and the match that selects the first line.

```sh
rg -n 'enum Status|match status|Status\.Bad|copyBytes\(line' examples/issue-http/src/header.alu
rg -n 'TrailingList|last:Variant|last:Arm|p\.arm\(' src/adr_0062_parser_architecture/grammar.lalrpop
rg -n 'declare_enum|variants\.is_empty' src/adr_0043_refinement_aliases.rs
rg -n 'missing match arm for' src/adr_0020_pattern_matching.rs
```

`Status.Bad` selects `HTTP/1.1 400 Bad Request`. Follow the capacity
check before the first copy. A short destination returns `HeaderError.Full`
without writing the line. The final variant has no comma. The final
arm has one. Neither choice changes which bytes the caller receives.

## Decision

Use the [grammar's existing list rule](../../src/adr_0062_parser_architecture/grammar.lalrpop)
for those two lists. Replace the repeated item plus optional last item
in each production with `TrailingList<Variant>?` or `TrailingList<Arm>?`.
Use `unwrap_or_default()` as `ParenList` does. Delete both
`into_iter().chain(last).collect()` expressions.

An absent list yields an empty vector. A present list starts with one
item, requires a comma before each later item and allows one final comma.
Keep the existing `Variant` and `Arm` actions, including `p.arm`, the
pattern span and the end of the body. Preserve declaration order for
variant tags and source order for arm tests. Do not change the rules for
payload arguments, record splits or handler captures.

The 91 enum declarations and 206 match expressions need no caller edits.
The parser can drop both local list builders. A reader must follow
`TrailingList` to see the comma policy. The optional marker remains
visible at each use. Making the
list mandatory would move empty-list errors into the parser. That would
lose the checker's explanation of which variant or arm is missing.

## Compiler handoff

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

The audit ran on the original grammar. The compiler lane still needs to
regenerate the parser, check for conflicts and rerun the cases on its
revision. No public spelling is retired.
