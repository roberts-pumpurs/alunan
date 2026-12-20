# Prove what happens after a write

```alunan
Output.line(line)?;
Ok(true)
```

Can [report](../examples/line.alu) return success after a broken pipe? The [effect declaration](effect-chain.md) allows a write. The [Lean proof](../verification/Report.lean) checks what happens next.

## Inspect the checked program

Export Lean source from the repository root.

```sh
alunan dump-lean examples/line.alu --item report \
    --assume matches --assume Output.line
```

Each `--assume` replaces a call with a parameter. Follow the error edge of `.propagate` to `.retError`. The branch that constructs true is reachable only after success.

## Read the contract

```lean
theorem reportContract : Report.contract program := by
  intro line pattern hit reply hl hp
  have params : program.root.params = [.bytes, .bytes] := rfl
  cases hit <;> cases reply <;>
    simp [Program.run, checked, Program.entry, params, hl, hp, guard] <;> rfl
```

Each case of the [contract](../verification/ReportSpec.lean) checks both the requests and the result for every representable line and pattern.

| Match | Handler reply | Output requests | Result |
| --- | --- | --- | --- |
| No | Irrelevant | None | `Ok(false)` |
| Yes | Success | One, with the entire line | `Ok(true)` |
| Yes | Error | One, with the entire line | The same error |

A handler can discard the bytes and still reply with success. See the [concrete handlers](../verification/Installed.lean) and the [matcher proof](adr/0137-matcher-totality.md).

## Check the theorem locally

Run from the checkout root with Lean 4.36.0 and Alunan on your path.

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

Expect exit status 0. This checks the exported program under the two assumptions. LLVM and native I/O remain outside this proof.

## When two checksums agree

```alunan
let first = &bytes[0..2];
let before = checksum(first);
bytes[0] = b;
bytes[1] = a;
before == checksum(&bytes[0..2])
```

In [swapSum](../examples/rust-checksum/src/bin/reviewed.alu), 23 + 45 and 45 + 23 both give 68. A stale slice could return the right sum. The [reuse proof](adr/0204-checksum-reuse.md) also checks the order of bytes sent to Rust. Mapping the model's allocation token to a native address remains an assumption.

See the [Rust example](rust.md), [request traces](adr/0136-lean-requests.md) and [Lean mutation tests](../tests/lean.py).
