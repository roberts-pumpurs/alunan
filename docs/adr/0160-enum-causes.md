# 0160. Use a fieldless enum value as an error cause

Status: Accepted for the prototype

## Question

Did the sensor lose arbitration on the command or on the read address?
Can a second handler send another command?

```sh
rg -n 'ProbeStatus|ArbitrationLost|self.lost' src/library/sensor.alu
rg -n 'ProbeWrite_request|Lost' src/adr_0071_host_environments/chip_a.c
rg -n 'BusPhase|Unavailable' examples/weather/retry.alu
```

The [provider](../../src/adr_0071_host_environments/chip_a.c) checks the
controller after each bus write. The [endpoint](../../src/library/sensor.alu)
maps each loss to a portable phase. It marks the port unavailable
before [wrapping](0165-nested-enum-fields.md)
`TransferError.ArbitrationLost(0, phase)` in `BusError.Transfer`. The reader
has to follow the binding of `phase` to see which variants can reach
that return. All three paths share the same state change.

## Decision

A named [fieldless enum](0127-fieldless-enums.md) value can supply the
cause in `Err(value)`, an error constructor or `Raise.raise(value)`.
The declared error set must contain that enum. Aliases preserve the
declaration. Two distinct enums can use identical variant names and
still cannot stand in for one another. Raising requires the corresponding
[effect](0049-typed-raise.md).

The [checker](../../src/adr_0036_compiler_architecture/lower/errors.rs)
emits `EnumError` to pair the copied variant with its statically known
error tag. A wrapper carries that tag even when several error families
share the same ordinal. The original value remains usable. Matching the
result still follows the usual borrowing and transfer rules for errors.

The expected field determines the representation. In
`FinishError.Cleanup(Phase.Sent, cause)`, the first field keeps the
completed value and the second carries the error. Both fields accept
a named value or a literal variant of the required type.

## Evidence

Run `cargo test --locked -- fieldless error_positions enum_cleanup`.
[The example](../../tests/programs/enum-cause.alu) uses two enums with
identical variants. It passes a local through a union, two wrappers
and a typed catch. The [negative cases](../../src/adr_0009_recoverable_errors.rs)
substitute the other enum. [Cleanup](../../tests/library/finish-enum.alu)
checks the completed phase through both construction paths.

Run `uv run verify.py` in [examples/weather](../../examples/weather).
The [retry program](../../examples/weather/retry.alu) reports the first
loss phase only after a second handler observes `Unavailable`. The
emulator checks every register access. No reply byte has arrived at
any of the three loss points. Longer transfers and partial replies
remain outside this endpoint's contract.
