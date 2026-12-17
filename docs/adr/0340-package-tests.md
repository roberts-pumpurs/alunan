# 0340. Run named Boolean assertions in Alunan packages

Accepted for [packages](0068-packages.md) and [tooling defaults](0058-tooling-defaults.md).

## Question

Why does `bounds::failure::testPastEnd` fail? Can a filter run
`testLast` when a proof on a binary in the same package fails?

```sh
rg -n 'fn test[A-Z]|^use |fn contains' tests/test_command -g '*.alu'
rg -n 'testLast|verify.version|validVersion|version open' tests/test_command.rs
rg -n 'Plan::new|first_test|plan.execute|adr_0340_test::run' src/adr_0058_tooling_defaults.rs
```

[The failing assertion](../../tests/test_command/tests/failure.alu)
calls `inside(3, 3)`. Follow the import alias to
[`bounds::contains`](../../tests/test_command/src/lib.alu). It compares
the index with the length using `<`. The two arguments are equal.

The [proof test](../../tests/test_command.rs) adds a binary named
`range` alongside the suite of the same name. The binary accepts a
four-byte version. Follow the claim to
[`rejectLongVersion`](../../examples/websocket/verify/Specification.lean)
to see why the proof stays open. No assertion runs, even though
`testLast` would pass.

## Decision

Each direct `tests/*.alu` file in a selected package is a suite.
Discovery sorts packages by name and suites by filename. It rejects
links at the test directory or among its entries. A top-level function
whose name starts with `test` followed by an uppercase letter declares
one assertion. It takes no arguments, declares no effects and returns
`Bool`. A package named `search` can put this assertion
in `tests/matcher.alu` if its library exports `matches`.

```alu
use search::matches;

fn testLiteralMatch() -> Bool {
    matches(b"openChecked", b"Checked")
}
```

Run `alunan test --locked --filter testLiteralMatch` in the package.
The name `search::matcher::testLiteralMatch` identifies the package,
file stem and function. The filter matches a substring of that name.
Use `-p search` to select the package from a workspace or `--workspace`
to include all members. Without either flag, the command follows
[package selection](../../src/adr_0068_packages.rs) for `alunan check`.

A suite can import the package library and its dependencies through
ordinary public names. Private functions in a binary stay private.
Moving a matcher into the library costs a public declaration but lets
a test call the same implementation as the binary. The assertion needs
no entry point, host input or grant. Tests use the ordinary
[interpreter](../../src/adr_0036_compiler_architecture/interpret.rs).
The [assertion check](../../src/adr_0340_test/assertions.rs) rejects
reachable Rust calls because they require native execution.

The [command](../../src/adr_0058_tooling_defaults.rs) selects production
roots and plans required proofs before it appends the suites. The
compiler resolves the lock and checks every root. It runs the required
proofs on the production roots even when a suite shares a binary's name.
Only then does the [runner](../../src/adr_0340_test.rs) select assertions.
A filter skips execution of unrelated tests. It cannot hide a type
error in another suite or an open proof in the selected package.
An empty suite or a filter that matches nothing is an error.

The command reports each selected assertion and continues after a false
result. The diagnostic shows which expression returned false, even
when the function has several exits.
Exit status 0 means every selected assertion passed. Status 1 reports a
failed assertion or an open proof. Status 2 reports a command or check
error, including an empty selection. A failed proof returns before any
assertion runs.

## Checks

Run `cargo test --locked --test test_command` for package and workspace
selection. On macOS with Lean 4.36.0 installed through elan, add
`-- --include-ignored` to run the open proof case as well.
