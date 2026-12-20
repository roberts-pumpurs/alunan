# Write package tests

Save this as `tests/lines.alu` in the [comments package](tutorial.md).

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

Each `test` name starts its next word with a capital letter. The runner finds these functions in `tests/*.alu`. They take no arguments, declare no effects and pass when they return `true`.

## Run one case or all three

```sh
alunan test --locked --filter testEmpty
```

```text
ok comments::lines::testEmpty
```

The filter matches a substring of `package::file::function`. Drop it to run all three cases.

```sh
alunan test --locked
```

## Make the test fail

Remove `!` and rerun the filtered command.

```alunan
fn testEmpty() -> Bool {
    isComment(b"")
}
```

```text
FAILED comments::lines::testEmpty
```

Restore `!`. In a workspace, run `alunan test --workspace --locked`.

See the [runner rules](adr/0340-package-tests.md) or [test a failed write with a local handler](effect-chain.md#choose-a-handler).
