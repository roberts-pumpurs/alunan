# Prove what happens after a write

[Effects](effect-chain.md) tell us that `report` may ask to write a line. Can it claim success after the handler returns `BrokenPipe`? The [Lean theorem](../verification/Report.lean) checks that question against the control flow exported by the compiler.

## Inspect the checked program

Run this from the checkout root. The dump command emits Lean source. Running the Lean checker is a separate step.

```sh
alunan dump-lean examples/line.alu --item report \
    --assume matches --assume Output.line
```

Each `--assume` replaces a call with a parameter. Follow the error edge of `.propagate` to `.retError`. The branch that constructs true is reachable only after success.

## Read the contract

The [specification](../verification/ReportSpec.lean) asks about both the result and the sequence of requests. The theorem covers every representable line and pattern under the two assumptions.

| Match | Handler reply | Output requests | Result |
| --- | --- | --- | --- |
| No | Irrelevant | None | `Ok(false)` |
| Yes | Success | One, with the entire line | `Ok(true)` |
| Yes | Error | One, with the entire line | The same error |

The proof splits on the match and reply, then evaluates the exported branches. A success reply does not guarantee terminal delivery. A handler can accept the bytes and discard them. [Concrete handler proofs](../verification/Installed.lean) and the [matcher proof](adr/0137-matcher-totality.md) address separate parts of the example.

## Check the theorem locally

Use Lean 4.36.0 and the installed Alunan compiler. From the repository root, copy the model and proof into a temporary directory, generate the subject from the current program and check all four modules.

```sh
proof=$(mktemp -d)
cp verification/Alunan.lean verification/ReportSpec.lean verification/Report.lean "$proof/"
alunan dump-lean examples/line.alu --item report --assume matches --assume Output.line > "$proof/Subject.lean"
(
  cd "$proof" || exit 1
  export LEAN_PATH=.
  lean -o Alunan.olean Alunan.lean &&
  lean -o ReportSpec.olean ReportSpec.lean &&
  lean -o Subject.olean Subject.lean &&
  lean Report.lean
)
```

A successful run ends with status 0. Open `Report.lean` in the temporary directory and look for `reportContract`. Its cases cover the matcher result and the reply. The subject came from the exact program you exported.

## When two checksums agree

Swap two bytes and add them again. The sum stays the same, even if a stale slice sends Rust the old bytes. The [checksum reuse proof](adr/0204-checksum-reuse.md) also checks the order of the bytes presented on the second call. Mapping the model's allocation token to a native address remains an assumption.

Read [the Rust example](rust.md) to trace the loan, [the report decision](adr/0136-lean-requests.md) to inspect request traces, and [the Lean test driver](../tests/lean.py) for mutation checks. These results cover specific exported programs. They do not prove the entire compiler, LLVM or the operating system correct.
