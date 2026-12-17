# 0158. Preserve count bounds across trait calls

Status: Accepted for the prototype

## Question

Why can a generic reader return `into[n - 1]` after a short UART
receive? Could a different implementation return zero or claim more
bytes than fit?

```sh
rg -n 'fn lastByte|impl Receive' tests/library/serial.alu
rg -n 'type Progress|trait Receive' src/library/serial.alu
rg -n 'result_bound|matches_operation' src/adr_0036_compiler_architecture/{resolve,lower}/traits.rs
```

[The reader](../../tests/library/serial.alu) rules out an empty
destination before calling `receive`. The [trait](../../src/library/serial.alu)
returns `Result<Progress(into.len()), SerialError>`. Following the alias
adds one lookup. It gives senders and receivers the same rule.

```alunan
pub type Progress(capacity: usize) = { n: usize | n <= capacity && (n > 0 || n == capacity) };
```

A successful count fits the buffer. Zero is possible only when the
buffer is empty. On success with a nonempty buffer, the last index
therefore lies between zero and the buffer length minus one.

## Decision

Allow the same [count bounds](0043-refinement-aliases.md) on scalar
trait results and on the success value of a Result that ordinary
functions can declare. Check the implementation even when no caller
selects it. Match the resolved bound by argument position. A method
can rename a destination. It cannot replace its length with the
length of another argument or omit the bound.

The [resolver](../../src/adr_0036_compiler_architecture/resolve/traits.rs)
compares signatures before adding the receiver to the implementation.
It shifts references to explicit arguments by one when inserting
`self`. The [call site](../../src/adr_0036_compiler_architecture/lower/traits.rs)
binds the declaration to the actual arguments before inserting the
receiver. Both concrete and generic callers get the declared proof.
No count check or trait lookup runs at the call site.

The bound says how many bytes the implementation may report. It
cannot prove that the implementation copied them or that a UART
finished transmitting. See [the loopback test](0076-portable-hardware-interfaces.md#serial-evidence)
for those checks. Error payloads carry no success bound.

## Checks

Run `cargo test --locked trait_results_bind` for two buffers with
different roles. Run `cargo test --locked serial_progress_bounds` for
a short transfer, a stalled receiver and an overrun. Check, build and
run reject zero progress on nonempty input, a count of two for a
possible one-byte buffer, a missing bound and indexing without the
empty-buffer guard.
