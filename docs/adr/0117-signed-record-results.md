# 0117. Carry signed seconds in a record result

Status: Accepted for the prototype

## Question

Can the instant one nanosecond before the Unix epoch survive a call
through `Result` on a 32-bit target? Can the caller ignore the reading?

```sh
rg -n 'WallInstant|fn seconds' src/adr_0071_host_environments/services.alu
rg -n 'fn stamp|fn earlier|stamp\(min\)' tests/programs/signed-record.alu
rg -n 'record_result|ResultShape::Record' src/adr_0036_compiler_architecture
```

Read the [clock declaration](../../src/adr_0071_host_environments/services.alu)
for the field types. Follow the [return value](../../tests/programs/signed-record.alu)
through the question mark and match. The signature tells you which
record can arrive. To decide whether `Ok(_)` is legal, follow the
record fields to any nested owner.

## Decision

Add `i64` to core. Its range is −9,223,372,036,854,775,808 through
9,223,372,036,854,775,807 on every target. Write `-1i64` or `0i64`.
An expected i64 type also accepts an unsuffixed integer of
[either sign](0122-signed-status.md) in range. A comparison
requires equal types. Keep signed arithmetic outside the
[unsigned counter rules](0041-indexing-and-arithmetic.md).

The [interpreter](../../src/adr_0036_compiler_architecture/interpret.rs)
stores the bits in a word on the 64-bit compiler host. For comparisons
it flips the sign bit so unsigned order gives signed order. The
[solver](../../src/adr_0061_constraint_checking.rs) uses the same order.
It stores the bits of `-1i64` as a positive integer so they cannot
collide with the internal value for a failed result. The native
backend uses `int64_t`. A scalar union still carries one member tag.

Allow a record with no borrowed views as the success value of a
`Result`. A caller may ignore a record that owns no resource. An
owned buffer or file still requires transfer or cleanup. A question
mark in a loop introduces fresh field values on every successful
iteration. A bound on the first reading cannot justify indexing
with the next one.

[ADR 0131](0131-borrowed-record-results.md) extends this rule to
records with borrowed fields and no resource owners.
[finish](0018-finish.md) retains its existing set of work values.
A plain record cannot take the place of a cleanup owner.

Run `cargo test --locked signed_record_results` for rejection cases.
The [WASI checks](../../tests/wasi.py) run the signed record program
on both 32-bit targets with no imports.
