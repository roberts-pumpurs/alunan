# 0163. Return structs and fieldless enums from trait methods

Status: Accepted for the prototype

## Question

Can a driver pass a PWM period straight back to the output to request
full duty? Would the compiler catch a delay in nanoseconds at that call?

```sh
rg -n 'fn regulate|period\(|setDuty\(' tests/library/control.alu
rg -n 'struct Ticks|trait Duty' src/library/pwm.alu
rg -n 'fn method\(|matches_operation' src/adr_0036_compiler_architecture/resolve/traits.rs
```

[The driver](../../tests/library/control.alu) calls `output.period()`
through a [Duty](../../src/library/pwm.alu) bound. It moves the returned
`Ticks` into `setDuty`. Passing a raw counter fails even if the counter
has the same width as the only field in `Ticks`.

The name tells you the unit. It takes one more lookup to see the
width. Follow the receiver to `impl Duty<{}> for Output` to find the
period and the check against it. Another output can use a different
period. A `Ticks` value carries no proof that it fits a particular
output.

## Decision

[Traits](0006-traits-and-effects.md#trait-calls-in-the-compiler) can
return a struct or a fieldless enum directly or as the success value
of a `Result`. Require the declaration and implementation to name the
same type after resolving aliases. Two declarations with identical
fields or variants still define different types. Apply this check
even if no caller selects the implementation.

Reject returned structs containing borrowed views or owners, including
through nested fields. Trait calls have no contract for returning a
loan from the receiver or transferring an owned resource out of it.
[Ordinary functions](0131-borrowed-record-results.md) can still declare
the source of a borrowed result.

The compiler specializes calls with the existing record and enum
representations. It adds no runtime type tag to select an implementation.
The caller's `needs` clause uses the names in its own bounds. For
`O: Duty<P>`, a missing permission diagnostic names `P`. The spelling
of the trait's parameter `E` stays local to the trait.

## Checks

Run `cargo test --locked trait_returns` for lookalike types, a nested
byte view and a file owner. The [meter](../../tests/programs/trait-values.alu)
reports a mode, returns a signed reading and rejects a second read.
Run `cargo test --locked specialized_trait` for the sanitized native
build and `python3 tests/wasi.py` for both component profiles.

Run `cargo test --locked control_loop` to check the driver's three
effect parameters separately. The [device tests](0076-portable-hardware-interfaces.md#adc-pwm-and-delay-evidence)
exercise the same driver on a virtual board.
