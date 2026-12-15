# Alunan design

Start every design decision with what an agent can learn by searching
and reading the checked-in source. Prefer the design that makes behavior
easier to find, trace and review with plain text tools.

For each new ADR, give a concrete question about a program, the search
that helps answer it and any code the reader still has to follow. Explain
any tradeoff that makes the answer harder to find. See the
[guiding decision](docs/adr/0008-source-readability.md).

Prefer [compile-time enforcement](docs/adr/0032-compile-time-enforcement.md).
Avoid runtime storage or branches for facts the compiler establishes.
Make necessary runtime checks explicit and reuse the result while the
fact remains true.

Make [correctness the default](docs/adr/0058-tooling-defaults.md).
Keep required checks in `alunan check` and apply the same rules when
building or running code. Before adding a setting, show which task
needs a choice the tool cannot make from the source and target.
