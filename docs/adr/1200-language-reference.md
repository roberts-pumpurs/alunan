# 1200. Pair language rules with executable cases

## Why does `exitStatus(256)` return 2 when `toInt(256)` returns 256?

```sh
rg -n 'execute\(runOne\)|firstFailure|exitStatus|toInt\(' examples/tasks/src/{bin/run,lib}.alu
rg -n 'Conversion::ToInt|sign_bit|fn maximum' src/{adr_0061_constraint_checking,adr_0059_compiler_data,adr_0069_compilation_targets}.rs
rg -n 'n <= 255 &&|fn branch\(|Kind::And' src/adr_0114_unsigned_bits.rs src/adr_0036_compiler_architecture/lower.rs
```

The [serial command](../../examples/tasks/src/bin/run.alu) passes
`runOne` to [`execute`](../../examples/tasks/src/lib.alu). Follow the
first nonzero status to `exitStatus`. Its guard lets 255 through and
selects 2 for 256. The [conversion](0414-checked-int-conversion.md)
accepts either constant. Follow `Ty::sign_bit` to the target width to
see why the same conversion of 2,147,483,648 fails on wasm32.

The [shift example](../../src/adr_0114_unsigned_bits.rs) uses
`n <= 255 && toInt(n) < 8`. Follow the true branch of the left operand
in [`branch`](../../src/adr_0036_compiler_architecture/lower.rs).
Only that path reaches the conversion. Reverse the operands and the
checker rejects `toInt(n)` because `n` still has its full `usize` range.

## Decision

Use [reference version 1](../reference/README.md) to state the integer
and control flow rules. Keep the reasons in the linked decisions.
Pair each rule with a program and a counterexample. Record the target
and distinguish execution from checking. A compiler observation alone
cannot establish a language guarantee.

The [conformance cases](../../tests/conformance/README.md) use the
task package's own guard. A local copy of the function could keep
passing after the runner changed. The tradeoff is that a library edit
can now break the case. Follow the import to `exitStatus` to distinguish
a policy change from a conversion error.

The status package uses native output under `alunan run`. The
[runner](../../tests/conformance/run.py) also extracts the current
helper into a standalone program and runs it with an empty tool path.
The interpreter and native compiler share [lowering](0036-compiler-architecture.md).
They can agree after a compiler change drops a call or evaluates it twice. Compare each run with expected output as well as process status.
For a rejected program, locate the offending expression in the saved
source and compare its [byte range](0700-check-diagnostics.md) with
`alunan check --json`. A failure to load the package cannot establish
an overflow rule.
