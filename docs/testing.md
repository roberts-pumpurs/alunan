# Write package tests

Start in the [comments package](tutorial.md). Save the following file as `tests/lines.alu`.

```alunan
use comments::isComment;

fn testMarker() -> Bool {
    isComment(b"# heading")
}

fn testEmpty() -> Bool {
    !isComment(b"")
}

fn testLeadingSpace() -> Bool {
    !isComment(b" #")
}
```

## Run one case or all three

```sh
alunan test --locked
alunan test --locked --filter testEmpty
```

The first command runs all three cases. The second selects a substring of the full name, `comments::lines::testEmpty`. The pieces identify the package, file and function.

The runner looks directly under `tests/` for `.alu` files. Start each test name with `test` followed by an uppercase letter. A test takes no arguments, declares no effects and returns `Bool`. Returning false fails the case.

## Make the test fail

Remove the `!` from `testEmpty` and rerun the filtered command. The code still type-checks, but the assertion now expects an empty line to be a comment. Restore the negation and run the whole suite.

For a workspace use `alunan test --workspace --locked`. The [test runner design](adr/0340-package-tests.md) explains discovery, filtering and required proofs. To test a write failure without touching a terminal, [supply a local handler](effect-chain.md).
