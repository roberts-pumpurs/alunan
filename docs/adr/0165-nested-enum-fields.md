# 0165. Keep a fieldless enum inside a wrapped error

Status: Accepted for the prototype

## Question

When a read fails, did the device reject its address or time out
after two bytes of the reply? Did STOP also fail?

```sh
rg -n 'enum (BusError|TransferError|BusPhase)|fn complete' src/library/i2c.alu
rg -n 'ShortAndStop|AddressRejected|TransferAndStop' tests/library/i2c.alu
rg -n 'fieldless_enum|Payload::nested' src/adr_0043_refinement_aliases.rs src/adr_0036_compiler_architecture/interpret.rs src/adr_0039_native_backend/mod.rs
```

The [driver](../../tests/library/i2c.alu) receives one `BusError`.
`Transfer` and `TransferAndStop` both carry a `TransferError`.
The latter also reports that the controller failed to stop.
Follow the inner match to see whether it carries a count.
`AddressRejected` names the address phase alone.
`Timeout` names the phase and its confirmed byte count.

## Decision

Extend [wrapped errors](0159-wrapped-transfers.md) to accept a single
declared [fieldless enum](0160-enum-causes.md) in the first field of
the inner variant. The rule covers both one-field and two-field
variants. An alias for the enum has the same identity.

Store the ordinal in the first payload word. At the point where a
pattern binds that field, its type determines the enum declaration.
The native backend uses that declaration to restore the error tag.
The interpreter makes the same projection. Neither needs another
word or a runtime lookup.

This rule depends on knowing exactly one declaration. Two enums
can both have ordinal zero. The four bits reserved for a scalar
union member cannot hold every error tag. Reject a union of enum
families in this position, even if they have identical variants.
The limits on nested pairs and further wrappers still apply.

## Checks

```sh
cargo test --locked wrapped_transfer
cargo test --locked i2c_keeps
```

The [transfer example](../../tests/programs/wrapped-transfer.alu)
places `Phase` beyond the first 15 error tags. Both `At(Phase)` and
`Failed(Phase, Detail)` cross a wrapper. The second case also checks
the scalar union inside `Detail`. The `bothPhases` function borrows
both causes of a failed [finish](0018-finish.md). It checks that the
request and reply ordinals survive in their original positions.
The [negative case](../../src/adr_0009_recoverable_errors.rs)
tries to put either of two enum families into the first field.

The [virtual sensor](../../src/library/sensor.alu) reports the lost
phase with a zero count. The [retry program](../../examples/weather/retry.alu)
checks the count and phase, then verifies that a different handler
cannot start another transfer.
