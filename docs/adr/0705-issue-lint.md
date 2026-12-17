# 0705. Catch a discarded write in a tracker reply

## Question

What stops the tracker from sending the body after the header write fails?

```sh
rg -n 'fn frame|writeAll\(head\)|fn reply|!respond' examples/issues/src/main.alu
rg -n 'fn writeAll\(|WriteZero' src/library/writeAll.alu
rg -n 'readexactly|await read\(head\)' examples/issues/transport.py
```

The [launcher](../../examples/issues/transport.py) reads the header length
from the [private pipe](0733-issue-tracker.md#private-pipes) before it
reads the header. [`writeAll`](../../src/library/writeAll.alu) can fail
after writing only part of that header. Follow the failure in
[`frame`](../../examples/issues/src/main.alu) through `reply` and `respond`.
Each returns `false`, so `main` exits with status 2.

Replacing the guard with `discard writeAll(head);` passes `alunan check`.
Now `frame` tries the body even if the header failed. A successful body
write can make `frame` report success. Restore the guard to stop at the
first failed write.

```text
let Ok(_head) = writeAll(head) else { return false; };
```

## Decision

Keep the [policy](../../tests/issue-lints/lints/policy.toml) outside
the tracker. A fresh checkout needs no approval. The
[project rule](../../tests/issue-lints/lints/issues/discarded_result.wat)
denies explicit discards of a `Result` without a trailing `?`, except for
direct `Stderr.line` and `Stdout.line` calls.

```sh
rg -n 'discarded_result|lint_v1|load8_u' tests/issue-lints
rg -n 'Fact::Discard|line_output|LineOutput::|Ty::Result' src/adr_0231_default_lints{.rs,/wasm.rs}
```

To read the rule's numeric tests, compare the
[version 1 record](0229-extensible-lints.md#write-a-rule) with the
[encoder](../../src/adr_0231_default_lints/wasm.rs). The first three
bytes for `discard writeAll(head);` are `2, 0, 0`. They mean `Result`,
other operation and no propagation. The rule sets byte 3 to 1.
The compiler maps that mark back to the statement.

The rule cannot identify `frame`, the pipe or even `writeAll`.
`discard parse(head);` produces the same record. Review the reported
statement to decide how to handle the error. A search for `writeAll`
alone misses the policy. Search for `issues/discarded_result` to find
the level and the repair message.

## Check the rule

Read the policy and rule before running the
[verifier](../../tests/issue-lints/verify.py) at the repository root.

```sh
python3 -B tests/issue-lints/verify.py "$PWD/target/debug/alunan"
```

The verifier copies the tracker and its locked dependencies. It compares
the trust ID from `alunan lint inspect` with a fixed
[reviewed ID](0246-project-lint-rules.md). It supplies `ALUNAN_LINT_TRUST`
only to test subprocesses. With approval, `alunan lint --locked` passes
on the original source. On the changed copy, lint exits 1 with
`deny[issues/discarded_result@1.0.0]` at `src/main.alu:18:5`.

Missing approval gives status 2. Substituting the
[diagnostic rule](../../tests/lints/team/lost_diagnostic.wat) also gives
status 2 because its digest differs. Updating the pin changes the policy
bytes, so the previous approval fails.

Even with an invalid policy, `check`, `build` and `run` accept the
changed caller. A malformed request reaches `frame` and returns HTTP 400.
The verifier checks the diagnostic without forcing a pipe failure.
The [weather workspace](../../examples/weather/alunan.toml) still passes
lint without approval.
