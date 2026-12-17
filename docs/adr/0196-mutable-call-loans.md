# 0196. Transfer whole arrays through internal Lean calls

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).

## Question

When a helper passes two mutable arrays in reverse order, which
caller slot receives each write? What if the helper returns an error?

```sh
rg -n 'fn forward|fn observe|fn checkedWrite|fn afterError' verification/loans.alu
target/debug/alunan dump-lean --machine --item observe verification/loans.alu
rg -n 'loans |distinctLoans|suspend |returning ' verification/Alunan.lean
rg -n 'exclusive|restored' verification/LoanChecks.lean
```

Look at the operands of the call in `forward`. Parameter zero takes
slot one. Parameter one takes slot zero. Follow both returns to the
array reads in `observe`.

## Decision

An internal call can lend a [fixed array](0191-local-byte-arrays.md)
to a mutable parameter. Pair each such parameter with its argument
slot. Check the types and reject duplicate slots in Lean. Keep mutable
arrays out of root parameters, assumed calls and results. See
[0198](0198-mutable-handler-input.md) for installed handlers.

Move each array's contents into the child frame and clear the caller
slot. When the child returns, use the instruction immediately before
the saved offset to recover the pairs. Restore each array before
writing the result or propagating an error. Reuse the same rule for
a nested call. Recovering the pairs costs a lookup on return but
keeps one source for the operand order.

Exclusivity lets the machine represent a loan by moving a value.
Native code passes a pointer. The compiler's loan check still rules
out conflicting accesses. [Mutable subranges](0197-mutable-ranges.md)
use offsets to preserve the rest of the parent array.

## Check

Run `cargo test --locked --test lean` and `python3 -Bu tests/lean.py`.
Inspect both suspended frames. Prove that the caller reads the byte
written by the innermost helper for every u8 input. Replace two
distinct operands with the same slot and reject the graph. Compare
the interpreter, native executable and Lean on both successful reads
and a failed read after a write. Reject an assumed mutable helper.
